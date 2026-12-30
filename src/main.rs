#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! PodsControl — Apple iOS 26 "Liquid Glass" AirPods Controller for Windows.
//!
//! Ultra-lean native Win32 + Direct2D + DirectWrite architecture:
//! - < 10 MB RAM in system tray, < 18 MB RAM while open & animating
//! - 0.00% CPU & zero battery impact when idle (100% kernel event-driven `GetMessageW`, zero polling threads!)
//! - 100% safe user-space Bluetooth LE & CoreAudio integration (zero kernel drivers, zero Test Mode)

mod aap_bridge;
mod ble_scanner;
mod config;
mod d2d_canvas;
mod glass_shader;
mod glass_theme;
mod icon_art;
mod icon_gen;
mod pod_tracker;
mod protocol;
mod ui;
mod updater;
mod win_integration;

use aap_bridge::{AapSerialBridge, BridgeStatus};
use ble_scanner::{BleAdvertisementUpdate, SafeBleScanner};
use config::AppConfig;
use d2d_canvas::{D2DEngine, D2DGlassSurface, D2DPainter, RectF};
use glass_shader::{GlassShaderParams, LiquidGlassFx};
use icon_gen::{create_media_thumb_hicon, create_taskbar_hicon, create_tray_hicon, MediaIcon};
use protocol::{AapEvent, AirPodsState};
use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use ui::{LiquidUiState, UiAction, MAIN_H, MAIN_W, POPUP_H, POPUP_W};
use win_integration::{
    connect_and_switch_to_airpods, get_airpods_volume_and_mute, get_master_volume,
    get_media_session_snapshot, is_media_playing, list_audio_render_endpoints, media_next_track,
    media_previous_track, media_seek_fraction, pause_media_if_playing, query_paired_airpods,
    resume_media_if_paused, send_toast, set_airpods_mute, set_airpods_volume,
    set_default_audio_endpoint, set_master_volume, switch_to_non_airpods_output,
    toggle_media_play_pause, trim_process_working_set, AudioEndpointInfo,
};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ScreenToClient, PAINTSTRUCT,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent,
    UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    VK_SNAPSHOT,
};
use windows::Win32::UI::Shell::{
    ITaskbarList3, ShellExecuteW, Shell_NotifyIconW, TaskbarList, NIF_ICON, NIF_MESSAGE, NIF_TIP,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, THBF_ENABLED, THBN_CLICKED, THB_FLAGS,
    THB_ICON, THB_TOOLTIP, THUMBBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, GetSystemMenu,
    KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SendMessageW, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW,
    TrackPopupMenu, TranslateMessage, CW_USEDEFAULT, HICON, HTCAPTION, HWND_NOTOPMOST,
    HWND_TOPMOST, ICON_BIG, ICON_SMALL, IDC_ARROW, MF_SEPARATOR, MF_STRING, MSG, SPI_GETWORKAREA,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_NCLBUTTONDOWN, WM_PAINT, WM_RBUTTONUP, WM_SETICON,
    WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_TRAYICON: u32 = WM_APP + 10;
const WM_BLE_WAKE: u32 = WM_APP + 11;
const WM_BRIDGE_WAKE: u32 = WM_APP + 12;
const WM_SHOW_EXISTING: u32 = WM_APP + 13;
const WM_UPDATE_WAKE: u32 = WM_APP + 14;
const WM_CONNECTION_CHANGED: u32 = WM_APP + 15;
const WM_BLE_STOPPED: u32 = WM_APP + 16;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

const TIMER_ANIM: usize = 1;
const TIMER_VOL_SYNC: usize = 2;
const TIMER_EAR_PAUSE: usize = 3;
const TIMER_BLE_RETRY: usize = 4;
/// How often to try restarting BLE scanning while it is down.
const BLE_RETRY_MS: u32 = 15_000;
/// Repaints Settings once a manual update check has shown "Checking" long enough to be seen.
const TIMER_UPDATE_SHOWN: usize = 5;
const UPDATE_MIN_CHECKING_MS: u32 = 800;
/// PodsControl lives in the tray for days, so it re-checks for updates now and then.
const TIMER_UPDATE_PERIODIC: usize = 6;
const UPDATE_PERIODIC_MS: u32 = 12 * 60 * 60 * 1000;
const TIMER_ULTRA_BG: usize = 7;
const TIMER_SNIP_WATCH: usize = 8;
/// Repaints once the pointer has rested long enough for hover text.
const TIMER_HOVER_TEXT: usize = 9;
const SNIP_WATCH_INTERVAL_MS: u32 = 30;
/// How long a single "AirPod removed" packet must go uncontradicted before it counts.
const EAR_CONFIRM: Duration = Duration::from_millis(600);
/// How long the windows stay visible to screenshots after the last sign of a snip.
const SNIP_HOLD: Duration = Duration::from_secs(3);
// 10ms hits every 15.625ms Windows kernel tick (true ~64fps instead of quantizing 16ms -> 31.25ms = 32fps!)
const FRAME_INTERVAL_MS: u32 = 10;
const ULTRA_BG_INTERVAL_MS: u32 = 120; // Smooth ~8fps live background refraction without starving the UI thread

const HK_TOGGLE_UI: i32 = 101;
const HK_CONNECT_AUDIO: i32 = 102;
const HK_CYCLE_ANC: i32 = 103;

const MENU_OPEN: usize = 2001;
const MENU_CONNECT: usize = 2002;
const MENU_POPUP: usize = 2003;
const MENU_QUIT: usize = 2004;
const MENU_PLAY_PAUSE: usize = 2005;
const MENU_MUTE: usize = 2006;
const MENU_UPDATE: usize = 2007;
const MENU_PREV_TRACK: usize = 2008;
const MENU_NEXT_TRACK: usize = 2009;

// Taskbar System Menu IDs (must be < 0xF000 and aligned to 0x10 for WM_SYSCOMMAND)
const SYSMENU_PLAY_PAUSE: usize = 0x2010;
const SYSMENU_MUTE: usize = 0x2020;
const SYSMENU_CONNECT: usize = 0x2030;

/// Message id Explorer broadcasts when the taskbar is (re)created, e.g. after Explorer restarts.
static TASKBAR_CREATED_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const THB_PREV: u32 = 0x3001;
const THB_PLAY_PAUSE: u32 = 0x3002;
const THB_NEXT: u32 = 0x3003;

thread_local! {
    static APP: RefCell<Option<AppController>> = const { RefCell::new(None) };
}

fn main() {
    // Single instance: a second launch shows the running instance's window and exits.
    // The named mutex closes the race where two launches both start before either window
    // exists (e.g. the login entry and a manual start at the same time).
    unsafe {
        use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows::Win32::System::Threading::CreateMutexW;

        let mutex = CreateMutexW(None, false, w!("Local\\PodsControl.SingleInstance"));
        let already_running = mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS;
        // Keep the mutex handle open for the life of the process.
        std::mem::forget(mutex);
        if already_running {
            if let Ok(existing) = FindWindowW(w!("PodsControlLiquidMain"), PCWSTR::null()) {
                if !existing.is_invalid() {
                    let _ = PostMessageW(existing, WM_SHOW_EXISTING, WPARAM(0), LPARAM(0));
                }
            }
            return;
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let start_minimized = std::env::args().any(|a| a == "--minimized" || a == "-m");

    let Ok(d2d) = D2DEngine::new() else {
        return;
    };

    let (main_hwnd, popup_hwnd) = unsafe {
        let Ok(pair) = create_app_windows() else {
            return;
        };
        pair
    };

    unsafe {
        TASKBAR_CREATED_MSG.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    let mut controller = AppController::new(d2d, main_hwnd, popup_hwnd);
    controller.apply_glass_appearance();
    controller.init_tray_and_hotkeys();
    controller.refresh_audio_and_paired_status(false);
    win_integration::register_notification_identity();
    controller.check_for_updates(false);
    unsafe {
        SetTimer(main_hwnd, TIMER_UPDATE_PERIODIC, UPDATE_PERIODIC_MS, None);
    }
    if controller.config.auto_unmute_on_start && controller.state.airpods_muted {
        set_airpods_mute(&controller.config.preferred_device_name, false);
        controller.state.airpods_muted = false;
    }

    if !start_minimized {
        controller.show_main_flyout();
    } else {
        trim_process_working_set();
    }

    APP.with(|cell| {
        *cell.borrow_mut() = Some(controller);
    });

    // 100% Zero-Polling Kernel Message Loop (0.00% CPU when idle!)
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    APP.with(|cell| {
        if let Some(mut app) = cell.borrow_mut().take() {
            app.shutdown_cleanup();
        }
    });
}

unsafe fn create_app_windows() -> windows::core::Result<(HWND, HWND)> {
    let hinstance = GetModuleHandleW(None)?;
    let cursor = LoadCursorW(None, IDC_ARROW)?;

    let main_class_name = w!("PodsControlLiquidMain");
    let initial_big_icon = create_taskbar_hicon(None, true, false).unwrap_or_default();
    let wc_main = WNDCLASSW {
        lpfnWndProc: Some(main_wnd_proc),
        hInstance: hinstance.into(),
        hIcon: initial_big_icon,
        hCursor: cursor,
        lpszClassName: main_class_name,
        ..Default::default()
    };
    RegisterClassW(&wc_main);

    let popup_class_name = w!("PodsControlLiquidPopup");
    let wc_popup = WNDCLASSW {
        lpfnWndProc: Some(popup_wnd_proc),
        hInstance: hinstance.into(),
        hCursor: cursor,
        lpszClassName: popup_class_name,
        ..Default::default()
    };
    RegisterClassW(&wc_popup);

    let sys_dpi = GetDpiForSystem().max(96) as f32;
    let scale = sys_dpi / 96.0;
    let main_px_w = (MAIN_W * scale).round() as i32;
    let main_px_h = (MAIN_H * scale).round() as i32;
    let pop_px_w = (POPUP_W * scale).round() as i32;
    let pop_px_h = (POPUP_H * scale).round() as i32;

    let main_hwnd = CreateWindowExW(
        WS_EX_LAYERED,
        main_class_name,
        w!("PodsControl"),
        WS_POPUP,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        main_px_w,
        main_px_h,
        None,
        None,
        hinstance,
        None,
    )?;

    // Add quick playback/audio controls to the Taskbar button's right-click System Menu too
    let sys_menu = GetSystemMenu(main_hwnd, false);
    if !sys_menu.is_invalid() {
        let _ = AppendMenuW(sys_menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            sys_menu,
            MF_STRING,
            SYSMENU_PLAY_PAUSE,
            w!("Play / Pause Media"),
        );
        let _ = AppendMenuW(
            sys_menu,
            MF_STRING,
            SYSMENU_MUTE,
            w!("Mute / Unmute AirPods"),
        );
        let _ = AppendMenuW(
            sys_menu,
            MF_STRING,
            SYSMENU_CONNECT,
            w!("Switch Audio Output"),
        );
    }

    let popup_hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        popup_class_name,
        w!("AirPods Continuity"),
        WS_POPUP,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        pop_px_w,
        pop_px_h,
        None,
        None,
        hinstance,
        None,
    )?;

    Ok((main_hwnd, popup_hwnd))
}

// ============================================================================
// Application State & Hardware Coordinator
// ============================================================================

struct AppController {
    d2d: D2DEngine,
    main_hwnd: HWND,
    popup_hwnd: HWND,
    main_rt: Option<D2DGlassSurface>,
    /// Current height of the main window in DIPs; it follows the shown tab.
    main_h: f32,
    popup_rt: Option<D2DGlassSurface>,
    main_fx: Option<LiquidGlassFx>,
    popup_fx: Option<LiquidGlassFx>,
    backdrop_dirty: bool,
    popup_backdrop_dirty: bool,
    ultra_pending_paint: bool,
    /// While set, a screenshot is in progress and our windows must show up in it.
    snip_hold_until: Option<Instant>,

    main_visible: bool,
    timer_armed: bool,
    tracking_mouse_main: bool,
    tracking_mouse_popup: bool,

    config: AppConfig,
    state: AirPodsState,
    ui: LiquidUiState,
    popup_mouse: Option<(f32, f32)>,

    // Safe Passive BLE + Optional Serial AAP Bridge
    ble_scanner: Option<SafeBleScanner>,
    ble_rx: Receiver<BleAdvertisementUpdate>,
    /// Kept to restart scanning after Bluetooth was off or the watcher stopped.
    ble_tx: Sender<BleAdvertisementUpdate>,
    aap_bridge: Option<AapSerialBridge>,
    bridge_tx: Sender<BridgeStatus>,
    bridge_rx: Receiver<BridgeStatus>,
    update_tx: Sender<(updater::UpdateStatus, bool)>,
    update_rx: Receiver<(updater::UpdateStatus, bool)>,
    /// Tag of a newer release found by the last update check.
    available_update: Option<String>,
    serial_ports: Vec<String>,
    audio_endpoints: Vec<AudioEndpointInfo>,
    last_audio_query: Instant,

    // Continuity & Smart Sensors State Machine
    popup_opened_at: Option<Instant>,
    popup_manual_preview: bool,
    popup_suppressed_until_close: bool,
    was_case_open: bool,
    last_case_open_seen: Option<Instant>,
    prev_in_ear_count: Option<u8>,
    pending_in_ear: Option<(u8, u8)>, // (candidate_count, consecutive_hits)
    pending_pause_since: Option<Instant>,
    /// Filters out advertisements from other people's AirPods.
    pod_tracker: pod_tracker::PodTracker,
    /// Live connect/disconnect notifications for the paired AirPods.
    connection_watch: Option<win_integration::ConnectionWatch>,
    paused_by_ear_detection: std::sync::Arc<std::sync::atomic::AtomicBool>,
    low_battery_notified: bool,
    saved_pre_duck_volume: Option<f32>,

    // Tray & Taskbar Icon Lifecycle
    taskbar_list: Option<ITaskbarList3>,
    taskbar_btn_created_msg: u32,
    thb_prev_icon: Option<HICON>,
    thb_play_icon: Option<HICON>,
    thb_pause_icon: Option<HICON>,
    thb_next_icon: Option<HICON>,
    thb_added: bool,
    thb_last_playing: Option<bool>,
    current_hicon: Option<HICON>,
    current_taskbar_hicon: Option<HICON>,
    last_tray_sig: (Option<u8>, bool, bool),
}

impl AppController {
    fn new(d2d: D2DEngine, main_hwnd: HWND, popup_hwnd: HWND) -> Self {
        let config = AppConfig::load();
        let ui = LiquidUiState::new(&config);

        let (ble_tx, ble_rx) = mpsc::channel();
        let ble_scanner = SafeBleScanner::start(
            ble_tx.clone(),
            main_hwnd.0 as isize,
            WM_BLE_WAKE,
            WM_BLE_STOPPED,
        )
        .ok();
        if ble_scanner.is_none() {
            // Bluetooth may be off at startup: keep trying in the background.
            unsafe {
                SetTimer(main_hwnd, TIMER_BLE_RETRY, BLE_RETRY_MS, None);
            }
        }

        let (bridge_tx, bridge_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let serial_ports = AapSerialBridge::available_ports();
        // Auto-detect in priority order: Protected Local HCI Proxy Pipe -> MagicAAP -> Configured COM Port
        let aap_bridge = AapSerialBridge::connect_named_pipe(
            bridge_tx.clone(),
            main_hwnd.0 as isize,
            WM_BRIDGE_WAKE,
        )
        .or_else(|| {
            AapSerialBridge::connect_magicaap(
                bridge_tx.clone(),
                main_hwnd.0 as isize,
                WM_BRIDGE_WAKE,
            )
        })
        .or_else(|| {
            if !config.aap_serial_port.is_empty() {
                AapSerialBridge::connect(
                    config.aap_serial_port.clone(),
                    bridge_tx.clone(),
                    main_hwnd.0 as isize,
                    WM_BRIDGE_WAKE,
                )
            } else {
                None
            }
        });

        Self {
            d2d,
            main_hwnd,
            popup_hwnd,
            main_rt: None,
            main_h: MAIN_H,
            popup_rt: None,
            main_fx: None,
            popup_fx: None,
            backdrop_dirty: true,
            popup_backdrop_dirty: true,
            ultra_pending_paint: false,
            snip_hold_until: None,
            main_visible: false,
            timer_armed: false,
            tracking_mouse_main: false,
            tracking_mouse_popup: false,
            config,
            state: AirPodsState::default(),
            ui,
            popup_mouse: None,
            ble_scanner,
            ble_tx,
            ble_rx,
            aap_bridge,
            bridge_tx,
            bridge_rx,
            update_tx,
            update_rx,
            available_update: None,
            serial_ports,
            audio_endpoints: Vec::new(),
            last_audio_query: Instant::now() - Duration::from_secs(30),
            popup_opened_at: None,
            popup_manual_preview: false,
            popup_suppressed_until_close: false,
            was_case_open: false,
            last_case_open_seen: None,
            prev_in_ear_count: None,
            pending_in_ear: None,
            pending_pause_since: None,
            pod_tracker: pod_tracker::PodTracker::default(),
            connection_watch: None,
            paused_by_ear_detection: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            low_battery_notified: false,
            saved_pre_duck_volume: None,
            current_hicon: None,
            current_taskbar_hicon: None,
            last_tray_sig: (Some(255), false, false),
            taskbar_list: unsafe {
                windows::Win32::System::Com::CoCreateInstance(
                    &TaskbarList,
                    None,
                    windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
                )
                .ok()
            },
            taskbar_btn_created_msg: unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) },
            thb_prev_icon: create_media_thumb_hicon(MediaIcon::Prev),
            thb_play_icon: create_media_thumb_hicon(MediaIcon::Play),
            thb_pause_icon: create_media_thumb_hicon(MediaIcon::Pause),
            thb_next_icon: create_media_thumb_hicon(MediaIcon::Next),
            thb_added: false,
            thb_last_playing: None,
        }
    }

    fn build_shader_params(&self, w: u32, h: u32, hwnd: HWND) -> GlassShaderParams {
        let dpi = unsafe { GetDpiForWindow(hwnd).max(96) as f32 };
        let scale = dpi / 96.0;
        let th = glass_theme::current();
        let tr = self.config.glass_transparency.clamp(0.0, 1.0);
        let bl = self.config.glass_blur.clamp(0.0, 1.0);
        let ds = self.config.glass_distortion.clamp(0.0, 1.0);

        let (base_tint_max, sat) = match self.config.glass_style {
            config::GlassStyle::Clear => (0.14, 1.42),
            config::GlassStyle::Frosted => (0.34, 1.32),
            config::GlassStyle::Tinted | config::GlassStyle::Acrylic => (0.50, 1.22),
        };
        // At tr = 1.0, tint approaches 0.0 (literally a plain crystal sheet of glass!)
        let tint_alpha = (base_tint_max * (1.0 - tr * 0.94)).clamp(0.0, 0.65);

        GlassShaderParams {
            size: [w as f32, h as f32],
            radius: 24.0 * scale,
            // Thick sculpted glass slab bevel along the outer edge
            bevel: (18.0 + ds * 24.0) * scale,
            // Independently adjustable blur from razor clear (0px) to creamy thick frost (24px)
            blur_px: (bl * 24.0) * scale,
            // Real Snell-style edge bending displacement (0px .. 28px)
            refract_px: (ds * 28.0) * scale,
            // RGB chromatic dispersion along the curved bevel (0px .. 5.5px)
            chroma_px: (ds * 5.5) * scale,
            tint_alpha,
            tint_color: [
                th.acrylic_r as f32 / 255.0,
                th.acrylic_g as f32 / 255.0,
                th.acrylic_b as f32 / 255.0,
            ],
            saturation: sat,
            rim_boost: 1.05 + tr * 0.45,
            dpi_scale: scale,
            _pad: [0.0; 2],
        }
    }

    fn set_layered_ex_style(hwnd: HWND, layered: bool) {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        };
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let next = if layered {
                ex | WS_EX_LAYERED.0
            } else {
                ex & !WS_EX_LAYERED.0
            };
            if next != ex {
                let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn uses_refracted_layered_glass(&self) -> bool {
        !self.config.glass_style.is_win11_acrylic()
            && self.config.glass_quality != config::GlassQuality::Eco
    }

    fn apply_glass_appearance(&mut self) {
        glass_theme::apply_config(&self.config);
        self.sync_capture_exclusion();
        self.sync_snip_timer();
        self.backdrop_dirty = true;
        self.popup_backdrop_dirty = true;

        if self.config.glass_style.is_win11_acrylic() {
            // Native Windows 11 Fluent Acrylic: hardware DWM blur, native AA 8px corners & drop shadow, 0 refraction RAM!
            self.main_fx = None;
            self.popup_fx = None;
            Self::set_layered_ex_style(self.main_hwnd, false);
            Self::set_layered_ex_style(self.popup_hwnd, false);
            let th = glass_theme::current();
            win_integration::apply_win11_acrylic_window_style(
                self.main_hwnd.0 as isize,
                th.acrylic_alpha,
                th.acrylic_r,
                th.acrylic_g,
                th.acrylic_b,
            );
            win_integration::apply_win11_acrylic_window_style(
                self.popup_hwnd.0 as isize,
                th.acrylic_alpha,
                th.acrylic_r,
                th.acrylic_g,
                th.acrylic_b,
            );
        } else if self.config.glass_quality == config::GlassQuality::Eco {
            // Eco Liquid Glass: OS Acrylic blur + 24px rounded window region, 0 refraction buffers!
            self.main_fx = None;
            self.popup_fx = None;
            Self::set_layered_ex_style(self.main_hwnd, false);
            Self::set_layered_ex_style(self.popup_hwnd, false);
            let th = glass_theme::current();
            win_integration::apply_fluent_mica_window_style(self.main_hwnd.0 as isize, true);
            win_integration::apply_fluent_mica_window_style(self.popup_hwnd.0 as isize, true);
            win_integration::set_acrylic_blur_behind(
                self.main_hwnd.0 as isize,
                th.acrylic_alpha,
                th.acrylic_r,
                th.acrylic_g,
                th.acrylic_b,
            );
            win_integration::set_acrylic_blur_behind(
                self.popup_hwnd.0 as isize,
                th.acrylic_alpha,
                th.acrylic_r,
                th.acrylic_g,
                th.acrylic_b,
            );
        } else {
            // Balanced / Ultra Liquid Glass: UpdateLayeredWindow AA 24px corners + SDF bevel refraction
            Self::set_layered_ex_style(self.main_hwnd, true);
            Self::set_layered_ex_style(self.popup_hwnd, true);
            // `main_fx` and `popup_fx` are allocated lazily on paint & freed immediately on hide!
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(
                    self.main_hwnd,
                    windows::Win32::Graphics::Gdi::HRGN::default(),
                    true,
                );
                let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(
                    self.popup_hwnd,
                    windows::Win32::Graphics::Gdi::HRGN::default(),
                    true,
                );
            }
        }
        if self.main_visible {
            unsafe {
                let _ = InvalidateRect(self.main_hwnd, None, false);
            }
        }
        if self.popup_opened_at.is_some() {
            unsafe {
                let _ = InvalidateRect(self.popup_hwnd, None, false);
            }
        }
        self.sync_ultra_bg_timer();
    }

    /// Starts the live backdrop refresh timer ONLY while visible in `Ultra` Liquid Glass mode;
    /// kills it immediately in `Acrylic` / `Eco` / `Balanced` or when hidden to tray (0% idle CPU).
    fn sync_ultra_bg_timer(&self) {
        unsafe {
            if self.main_visible
                && self.uses_refracted_layered_glass()
                && self.config.glass_quality == config::GlassQuality::Ultra
            {
                SetTimer(self.main_hwnd, TIMER_ULTRA_BG, ULTRA_BG_INTERVAL_MS, None);
            } else {
                let _ = KillTimer(self.main_hwnd, TIMER_ULTRA_BG);
            }
        }
    }

    /// Refracted glass reads the desktop behind the window, so the window has to be hidden from
    /// captures, except while the user takes a screenshot. `Eco` / `Acrylic` never need hiding.
    fn sync_capture_exclusion(&self) {
        let snipping = self.snip_hold_until.is_some();
        let excluded = self.uses_refracted_layered_glass() && !snipping;
        LiquidGlassFx::set_capture_paused(snipping);
        LiquidGlassFx::set_excluded_from_capture(self.main_hwnd, excluded);
        LiquidGlassFx::set_excluded_from_capture(self.popup_hwnd, excluded);
    }

    /// Watches for screenshots only while a refracted glass window is on screen.
    fn sync_snip_timer(&mut self) {
        let visible = self.main_visible || self.popup_opened_at.is_some();
        if visible && self.uses_refracted_layered_glass() {
            unsafe {
                SetTimer(
                    self.main_hwnd,
                    TIMER_SNIP_WATCH,
                    SNIP_WATCH_INTERVAL_MS,
                    None,
                );
            }
        } else {
            unsafe {
                let _ = KillTimer(self.main_hwnd, TIMER_SNIP_WATCH);
            }
            if self.snip_hold_until.take().is_some() {
                self.sync_capture_exclusion();
            }
        }
    }

    fn on_snip_watch_tick(&mut self) {
        let down = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 };
        // Win+Shift is caught before S is pressed, so the windows are back before the snip starts.
        let chord = (down(VK_LWIN) || down(VK_RWIN)) && down(VK_SHIFT);
        // Any non-zero value also covers a tap between two ticks.
        let print_screen = unsafe { GetAsyncKeyState(VK_SNAPSHOT.0 as i32) } != 0;

        if chord || print_screen || win_integration::is_snipping_tool_foreground() {
            let starting = self.snip_hold_until.is_none();
            self.snip_hold_until = Some(Instant::now() + SNIP_HOLD);
            if starting {
                self.sync_capture_exclusion();
            }
        } else if self.snip_hold_until.is_some_and(|t| Instant::now() >= t) {
            self.snip_hold_until = None;
            self.sync_capture_exclusion();
            self.backdrop_dirty = true;
            self.popup_backdrop_dirty = true;
            unsafe {
                if self.main_visible {
                    let _ = InvalidateRect(self.main_hwnd, None, false);
                }
                if self.popup_opened_at.is_some() {
                    let _ = InvalidateRect(self.popup_hwnd, None, false);
                }
            }
        }
    }

    fn init_tray_and_hotkeys(&mut self) {
        let hicon = create_tray_hicon(None, false, false);
        let big_hicon = create_taskbar_hicon(None, false, false);
        self.current_hicon = hicon;
        self.current_taskbar_hicon = big_hicon;

        unsafe {
            if let Some(big) = big_hicon {
                let _ = PostMessageW(
                    self.main_hwnd,
                    WM_SETICON,
                    WPARAM(ICON_BIG as usize),
                    LPARAM(big.0 as isize),
                );
            }
            if let Some(small) = hicon {
                let _ = PostMessageW(
                    self.main_hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL as usize),
                    LPARAM(small.0 as isize),
                );
            }
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.main_hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_TRAYICON,
                hIcon: hicon.unwrap_or_default(),
                ..Default::default()
            };
            write_wide_tip(&mut nid.szTip, "PodsControl — Waiting for AirPods");
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);

            self.reregister_hotkeys();
            self.install_taskbar_media_buttons();
        }
    }

    fn install_taskbar_media_buttons(&mut self) {
        if self.thb_added {
            return;
        }
        let Some(ref tbl) = self.taskbar_list else {
            return;
        };
        unsafe {
            let _ = tbl.HrInit();
            let make_btn = |id: u32, icon: Option<HICON>, tip: &str| {
                let mut b = THUMBBUTTON {
                    dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                    iId: id,
                    hIcon: icon.unwrap_or_default(),
                    dwFlags: THBF_ENABLED,
                    ..Default::default()
                };
                write_wide_tip(&mut b.szTip, tip);
                b
            };
            let play_icon = if self.state.media_playing {
                self.thb_pause_icon
            } else {
                self.thb_play_icon
            };
            let play_tip = if self.state.media_playing {
                "Pause"
            } else {
                "Play"
            };
            let buttons = [
                make_btn(THB_PREV, self.thb_prev_icon, "Previous Track"),
                make_btn(THB_PLAY_PAUSE, play_icon, play_tip),
                make_btn(THB_NEXT, self.thb_next_icon, "Next Track"),
            ];
            if tbl.ThumbBarAddButtons(self.main_hwnd, &buttons).is_ok() {
                self.thb_added = true;
                self.thb_last_playing = Some(self.state.media_playing);
            }
        }
    }

    fn sync_taskbar_play_button(&mut self) {
        if !self.thb_added || self.thb_last_playing == Some(self.state.media_playing) {
            return;
        }
        let Some(ref tbl) = self.taskbar_list else {
            return;
        };
        let mut btn = THUMBBUTTON {
            dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
            iId: THB_PLAY_PAUSE,
            hIcon: if self.state.media_playing {
                self.thb_pause_icon
            } else {
                self.thb_play_icon
            }
            .unwrap_or_default(),
            dwFlags: THBF_ENABLED,
            ..Default::default()
        };
        write_wide_tip(
            &mut btn.szTip,
            if self.state.media_playing {
                "Pause"
            } else {
                "Play"
            },
        );
        unsafe {
            let _ = tbl.ThumbBarUpdateButtons(self.main_hwnd, &[btn]);
        }
        self.thb_last_playing = Some(self.state.media_playing);
    }

    fn reregister_hotkeys(&self) {
        unsafe {
            let _ = UnregisterHotKey(self.main_hwnd, HK_TOGGLE_UI);
            let _ = UnregisterHotKey(self.main_hwnd, HK_CONNECT_AUDIO);
            let _ = UnregisterHotKey(self.main_hwnd, HK_CYCLE_ANC);

            if !self.config.enable_global_hotkeys {
                return;
            }
            for (id, bind) in [
                (HK_TOGGLE_UI, self.config.hotkey_toggle_ui),
                (HK_CONNECT_AUDIO, self.config.hotkey_connect_audio),
                (HK_CYCLE_ANC, self.config.hotkey_cycle_anc),
            ] {
                if !bind.is_bound() {
                    continue;
                }
                let mut mods = MOD_NOREPEAT;
                if bind.ctrl {
                    mods |= MOD_CONTROL;
                }
                if bind.alt {
                    mods |= MOD_ALT;
                }
                if bind.shift {
                    mods |= MOD_SHIFT;
                }
                if bind.win {
                    mods |= MOD_WIN;
                }
                let _: HOT_KEY_MODIFIERS = mods;
                let _ = RegisterHotKey(self.main_hwnd, id, mods, bind.vk);
            }
        }
    }

    /// Adds the tray icon again after Explorer restarts; Explorer forgets every icon then.
    fn readd_tray_icon(&mut self) {
        unsafe {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.main_hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON,
                uCallbackMessage: WM_TRAYICON,
                hIcon: self.current_hicon.unwrap_or_default(),
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
        // Force the next update to rewrite the icon and tooltip.
        self.last_tray_sig = (Some(255), false, false);
        self.update_tray_icon_if_changed();
    }

    fn update_tray_icon_if_changed(&mut self) {
        let lowest = self.state.lowest_bud_battery();
        let charging = self.state.left_charging || self.state.right_charging;
        let sig = (lowest, self.state.connected_audio, charging);
        if sig == self.last_tray_sig {
            return;
        }
        self.last_tray_sig = sig;

        let new_icon = create_tray_hicon(lowest, self.state.connected_audio, charging);
        let new_big = create_taskbar_hicon(lowest, self.state.connected_audio, charging);
        unsafe {
            if let Some(big) = new_big {
                // Synchronous, so the window has switched icons before the old one is destroyed.
                let _ = SendMessageW(
                    self.main_hwnd,
                    WM_SETICON,
                    WPARAM(ICON_BIG as usize),
                    LPARAM(big.0 as isize),
                );
            }
            if let Some(small) = new_icon {
                // Synchronous, so the window has switched icons before the old one is destroyed.
                let _ = SendMessageW(
                    self.main_hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL as usize),
                    LPARAM(small.0 as isize),
                );
            }
            if let Some(old_big) = self
                .current_taskbar_hicon
                .replace(new_big.unwrap_or_default())
            {
                if !old_big.is_invalid() {
                    let _ = DestroyIcon(old_big);
                }
            }
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.main_hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_TIP,
                hIcon: new_icon.unwrap_or_default(),
                ..Default::default()
            };
            let tip = format!(
                "{} ({})\nL: {}  •  R: {}  •  Case: {}",
                self.state.device_name,
                if self.state.connected_audio {
                    "Connected"
                } else {
                    "Standby"
                },
                self.state
                    .left_battery
                    .map(|v| format!("{v}%"))
                    .unwrap_or_else(|| "—".into()),
                self.state
                    .right_battery
                    .map(|v| format!("{v}%"))
                    .unwrap_or_else(|| "—".into()),
                self.state
                    .case_battery
                    .map(|v| format!("{v}%"))
                    .unwrap_or_else(|| "—".into()),
            );
            write_wide_tip(&mut nid.szTip, &tip);
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);

            if let Some(old) = self.current_hicon.replace(new_icon.unwrap_or_default()) {
                if !old.is_invalid() {
                    let _ = DestroyIcon(old);
                }
            }
        }
    }

    // ========================================================================
    // Window Show / Hide & Ultra-Low-RAM Resource Trimming
    // ========================================================================

    fn show_main_flyout(&mut self) {
        self.backdrop_dirty = true;
        self.refresh_audio_and_paired_status(true);
        if !self.main_visible {
            self.fit_main_window();
            self.position_window_near_tray(self.main_hwnd, MAIN_W, self.main_h, 14);
        }
        self.main_visible = true;
        self.sync_ultra_bg_timer();
        self.sync_snip_timer();
        self.ui.on_window_shown(&self.state, &self.config);
        unsafe {
            let _ = ShowWindow(self.main_hwnd, SW_SHOW);
            self.apply_keep_on_top();
            let _ = SetForegroundWindow(self.main_hwnd);
            let _ = InvalidateRect(self.main_hwnd, None, false);
        }
        self.ensure_anim_timer();
        unsafe {
            SetTimer(self.main_hwnd, TIMER_VOL_SYNC, 1000, None);
        }
    }

    /// Pins the main window above other apps, or lets them cover it, as set in Settings.
    fn apply_keep_on_top(&self) {
        let level = if self.config.keep_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        unsafe {
            let _ = SetWindowPos(
                self.main_hwnd,
                level,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn hide_main_flyout(&mut self) {
        self.main_visible = false;
        self.ultra_pending_paint = false;
        self.sync_ultra_bg_timer();
        self.sync_snip_timer();
        self.ui.on_mouse_leave();
        unsafe {
            let _ = ShowWindow(self.main_hwnd, SW_HIDE);
            if self.popup_opened_at.is_none() {
                let _ = KillTimer(self.main_hwnd, TIMER_VOL_SYNC);
            }
        }
        // Release ALL off-screen surfaces, LUTs, & blur buffers -> minimal tray RAM & 0.00% CPU!
        self.main_rt = None;
        self.main_fx = None;
        self.stop_anim_timer_if_idle();
        if self.popup_opened_at.is_none() {
            trim_process_working_set();
        }
    }

    fn trigger_case_popup(&mut self, is_manual_preview: bool) {
        let was_open = self.popup_opened_at.is_some();
        self.popup_opened_at = Some(Instant::now());
        self.sync_snip_timer();
        self.popup_manual_preview = is_manual_preview;
        self.popup_backdrop_dirty = true;
        if !was_open {
            // Offset slightly left if main flyout is also open, otherwise bottom-right corner
            let right_margin = if self.main_visible {
                (MAIN_W as i32) + 28
            } else {
                18
            };
            self.position_window_near_tray(self.popup_hwnd, POPUP_W, POPUP_H, right_margin);
            unsafe {
                let _ = ShowWindow(self.popup_hwnd, SW_SHOWNOACTIVATE);
                let _ = InvalidateRect(self.popup_hwnd, None, false);
            }
        }
        self.ensure_anim_timer();
        unsafe {
            SetTimer(self.main_hwnd, TIMER_VOL_SYNC, 1000, None);
        }
    }

    fn dismiss_case_popup(&mut self, user_clicked_close: bool) {
        self.popup_opened_at = None;
        self.popup_manual_preview = false;
        self.sync_snip_timer();
        if user_clicked_close && self.was_case_open {
            // Stay closed until the case is physically closed and reopened!
            self.popup_suppressed_until_close = true;
        }
        self.popup_mouse = None;
        unsafe {
            let _ = ShowWindow(self.popup_hwnd, SW_HIDE);
            if !self.main_visible {
                let _ = KillTimer(self.main_hwnd, TIMER_VOL_SYNC);
            }
        }
        self.popup_rt = None;
        self.popup_fx = None;
        self.stop_anim_timer_if_idle();
        if !self.main_visible {
            trim_process_working_set();
        }
    }

    fn position_window_near_tray(&self, hwnd: HWND, dip_w: f32, dip_h: f32, right_gap_dip: i32) {
        unsafe {
            let mut work = RECT::default();
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work as *mut _ as *mut _),
                Default::default(),
            );
            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let scale = dpi / 96.0;
            let px_w = (dip_w * scale).round() as i32;
            let px_h = (dip_h * scale).round() as i32;
            let gap_x = (right_gap_dip as f32 * scale).round() as i32;
            let gap_y = (14.0 * scale).round() as i32;

            let x = (work.right - px_w - gap_x).max(work.left + 8);
            let y = (work.bottom - px_h - gap_y).max(work.top + 8);
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                px_w,
                px_h,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn ensure_anim_timer(&mut self) {
        if !self.timer_armed {
            unsafe {
                SetTimer(self.main_hwnd, TIMER_ANIM, FRAME_INTERVAL_MS, None);
            }
            self.timer_armed = true;
        }
    }

    fn stop_anim_timer_if_idle(&mut self) {
        if self.timer_armed && !self.main_visible && self.popup_opened_at.is_none() {
            unsafe {
                let _ = KillTimer(self.main_hwnd, TIMER_ANIM);
            }
            self.timer_armed = false;
        }
    }

    fn on_anim_tick(&mut self) {
        let mut keep_running = false;

        if self.main_visible {
            let main_moving = self.ui.step_physics(&self.state, &self.config);
            keep_running |= main_moving;
            unsafe {
                let _ = InvalidateRect(self.main_hwnd, None, false);
            }
        }

        if let Some(opened) = self.popup_opened_at {
            let elapsed = opened.elapsed().as_secs_f32();
            if self.popup_manual_preview && elapsed >= self.config.popup_duration_secs {
                self.dismiss_case_popup(false);
            } else {
                if self.popup_manual_preview || elapsed < 0.65 {
                    keep_running = true;
                }
                unsafe {
                    let _ = InvalidateRect(self.popup_hwnd, None, false);
                }
            }
        }

        // Auto-disarm VSync timer the instant all springs settle -> 0.00% CPU even when open!
        if !keep_running && self.timer_armed {
            unsafe {
                let _ = KillTimer(self.main_hwnd, TIMER_ANIM);
            }
            self.timer_armed = false;
        }
    }

    // ========================================================================
    // Direct2D Paint Routines
    // ========================================================================

    /// Resizes the main window to fit the shown tab, keeping its bottom edge in place.
    fn fit_main_window(&mut self) {
        let h = self.ui.window_height(&self.state);
        if (h - self.main_h).abs() < 0.5 {
            return;
        }
        self.main_h = h;
        unsafe {
            let scale = GetDpiForWindow(self.main_hwnd).max(96) as f32 / 96.0;
            let px_h = (h * scale).round() as i32;
            let mut r = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(self.main_hwnd, &mut r);
            let _ = SetWindowPos(
                self.main_hwnd,
                None,
                r.left,
                r.bottom - px_h,
                r.right - r.left,
                px_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        // Recreated at the new size on the next paint.
        self.main_rt = None;
        self.backdrop_dirty = true;
        // `Eco` rounds the corners with a fixed-size window region.
        if self.config.glass_quality == config::GlassQuality::Eco
            && !self.config.glass_style.is_win11_acrylic()
        {
            win_integration::apply_rounded_window_region(self.main_hwnd.0 as isize, 24.0);
        }
    }

    fn paint_main(&mut self) {
        self.fit_main_window();
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let paint_hdc = BeginPaint(self.main_hwnd, &mut ps);

            if self.main_rt.is_none() {
                self.main_rt = self.d2d.create_glass_surface(self.main_hwnd).ok();
            }
            if self.uses_refracted_layered_glass() && self.main_fx.is_none() {
                self.main_fx = LiquidGlassFx::new();
                self.sync_capture_exclusion();
                self.backdrop_dirty = true;
            }

            let mut gpu_ok = false;
            let force_cap = self.backdrop_dirty;
            if self.uses_refracted_layered_glass() {
                if let Some(ref surf) = self.main_rt {
                    let w = surf.px_w();
                    let h = surf.px_h();
                    let params = self.build_shader_params(w, h, self.main_hwnd);
                    if let (Some(ref mut surf), Some(ref mut fx)) =
                        (&mut self.main_rt, &mut self.main_fx)
                    {
                        if let Some(bits) = surf.bits_mut() {
                            gpu_ok = fx.render_refracted_backdrop(
                                self.main_hwnd,
                                w,
                                h,
                                &params,
                                force_cap,
                                bits,
                            );
                        }
                    }
                }
            }
            if gpu_ok {
                self.backdrop_dirty = false;
            }

            let mut recreate = false;
            if let Some(ref surf) = self.main_rt {
                surf.rt.BeginDraw();
                let painter = D2DPainter::new(&self.d2d, &surf.rt, surf.noise_brush.as_ref());
                self.ui.render_main_window(
                    &painter,
                    &self.state,
                    &self.config,
                    &self.audio_endpoints,
                    gpu_ok,
                );
                if surf.rt.EndDraw(None, None).is_ok() {
                    if gpu_ok {
                        surf.present_layered(self.main_hwnd);
                    } else {
                        surf.present_to_hdc(paint_hdc);
                    }
                } else {
                    recreate = true;
                }
            }
            if recreate {
                self.main_rt = None;
            }

            let _ = EndPaint(self.main_hwnd, &ps);
        }
        self.ultra_pending_paint = false;
    }

    fn paint_popup(&mut self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let paint_hdc = BeginPaint(self.popup_hwnd, &mut ps);

            if let Some(opened) = self.popup_opened_at {
                if self.popup_rt.is_none() {
                    self.popup_rt = self.d2d.create_glass_surface(self.popup_hwnd).ok();
                }
                if self.uses_refracted_layered_glass() && self.popup_fx.is_none() {
                    self.popup_fx = LiquidGlassFx::new();
                    self.sync_capture_exclusion();
                    self.popup_backdrop_dirty = true;
                }

                let mut gpu_ok = false;
                let force_pop = self.popup_backdrop_dirty
                    || self.config.glass_quality == config::GlassQuality::Ultra;
                if self.uses_refracted_layered_glass() {
                    if let Some(ref surf) = self.popup_rt {
                        let w = surf.px_w();
                        let h = surf.px_h();
                        let params = self.build_shader_params(w, h, self.popup_hwnd);
                        if let (Some(ref mut surf), Some(ref mut fx)) =
                            (&mut self.popup_rt, &mut self.popup_fx)
                        {
                            if let Some(bits) = surf.bits_mut() {
                                gpu_ok = fx.render_refracted_backdrop(
                                    self.popup_hwnd,
                                    w,
                                    h,
                                    &params,
                                    force_pop,
                                    bits,
                                );
                            }
                        }
                    }
                }
                if gpu_ok {
                    self.popup_backdrop_dirty = false;
                }

                let elapsed = opened.elapsed().as_secs_f32();
                let mut recreate = false;
                if let Some(ref surf) = self.popup_rt {
                    surf.rt.BeginDraw();
                    let painter = D2DPainter::new(&self.d2d, &surf.rt, surf.noise_brush.as_ref());
                    self.ui.render_case_popup(
                        &painter,
                        &self.state,
                        elapsed,
                        self.config.popup_duration_secs,
                        self.popup_manual_preview,
                        self.popup_mouse,
                        gpu_ok,
                    );
                    if surf.rt.EndDraw(None, None).is_ok() {
                        if gpu_ok {
                            surf.present_layered(self.popup_hwnd);
                        } else {
                            surf.present_to_hdc(paint_hdc);
                        }
                    } else {
                        recreate = true;
                    }
                }
                if recreate {
                    self.popup_rt = None;
                }
            }

            let _ = EndPaint(self.popup_hwnd, &ps);
        }
    }

    // ========================================================================
    // Event-Driven BLE, AAP Bridge & CoreAudio Handlers
    // ========================================================================

    fn on_ble_wake(&mut self) {
        let mut visual_changed = false;
        while let Ok(update) = self.ble_rx.try_recv() {
            if update.rssi < self.config.min_rssi_dbm {
                continue;
            }

            let rep = update.report;

            // Advertisements can't be tied to the paired device directly (their address is
            // random), so only adopt a new pair while the paired AirPods are connected to this
            // PC. While they aren't, only the already-known pair is accepted (so opening your
            // case still shows its battery and popup), and ear detection is skipped.
            let connected = self.state.connected_audio;

            // Ignore other people's AirPods, even when they are the same model.
            match self
                .pod_tracker
                .check(update.address, &rep, Instant::now(), connected)
            {
                pod_tracker::Verdict::Rejected => continue,
                pod_tracker::Verdict::AdoptedNew => {
                    // A different pair: don't compare its ear state with the previous one.
                    self.prev_in_ear_count = None;
                    self.pending_pause_since = None;
                }
                pod_tracker::Verdict::Accepted => {}
            }

            let prev_snapshot = (
                self.state.model,
                self.state.left_battery,
                self.state.right_battery,
                self.state.case_battery,
                self.state.left_charging,
                self.state.right_charging,
                self.state.case_charging,
                self.state.left_in_ear,
                self.state.right_in_ear,
                self.state.left_in_case,
                self.state.right_in_case,
                self.state.case_lid_open,
            );

            self.state.model = rep.model;
            self.state.rssi = update.rssi;
            self.state.last_updated = Some(Instant::now());

            if !self.state.aap_bridge_connected {
                // Only update pod battery & charging; if a pod disappears inside a closed case, preserve its docked state!
                self.state.left_battery = rep.left_battery;
                self.state.right_battery = rep.right_battery;
                // Preserve last-known case battery once lid closes (AirPods only broadcast case % while lid is open)
                if rep.case_battery.is_some() {
                    self.state.case_battery = rep.case_battery;
                }
                self.state.left_charging = rep.left_charging;
                self.state.right_charging = rep.right_charging;
                self.state.case_charging = rep.case_charging;
                if connected {
                    self.process_ear_detection(rep.left_in_ear, rep.right_in_ear);
                }
            }

            // Check gap BEFORE updating `last_case_open_seen` so closing the case (when BLE stops
            // broadcasting case %) and reopening it later ALWAYS fires `just_opened` cleanly!
            let gap_elapsed = self
                .last_case_open_seen
                .map(|t| t.elapsed() >= Duration::from_millis(1600))
                .unwrap_or(true);

            if rep.case_battery.is_some() {
                self.last_case_open_seen = Some(Instant::now());
            }
            let case_now_open = self
                .last_case_open_seen
                .map(|t| t.elapsed() < Duration::from_millis(1600))
                .unwrap_or(false);
            self.state.case_lid_open = case_now_open;

            // Stateful physical docking memory:
            // Stay docked while charging/absent inside a closed case; undock as soon as the lid opens
            // without charging OR the locked AirPods report the bud is in-ear & not charging.
            if self.state.left_charging || self.state.left_battery.is_none() {
                self.state.left_in_case = true;
            } else if (case_now_open && !self.state.left_charging)
                || (rep.left_in_ear && !self.state.left_charging)
            {
                self.state.left_in_case = false;
            }
            if self.state.right_charging || self.state.right_battery.is_none() {
                self.state.right_in_case = true;
            } else if (case_now_open && !self.state.right_charging)
                || (rep.right_in_ear && !self.state.right_charging)
            {
                self.state.right_in_case = false;
            }
            if self.state.left_in_case {
                self.state.left_in_ear = false;
            }
            if self.state.right_in_case {
                self.state.right_in_ear = false;
            }

            let new_snapshot = (
                self.state.model,
                self.state.left_battery,
                self.state.right_battery,
                self.state.case_battery,
                self.state.left_charging,
                self.state.right_charging,
                self.state.case_charging,
                self.state.left_in_ear,
                self.state.right_in_ear,
                self.state.left_in_case,
                self.state.right_in_case,
                self.state.case_lid_open,
            );
            if new_snapshot != prev_snapshot {
                visual_changed = true;
            }

            let just_opened = (!self.was_case_open || gap_elapsed) && case_now_open;
            let just_closed = self.was_case_open && !case_now_open;
            self.was_case_open = case_now_open;
            self.state.lid_open_counter = rep.lid_open_counter;
            self.state.primary_is_left = rep.primary_is_left;

            if gap_elapsed && case_now_open {
                self.popup_suppressed_until_close = false;
            }

            if just_closed {
                self.popup_suppressed_until_close = false;
                if self.popup_opened_at.is_some() && !self.popup_manual_preview {
                    self.dismiss_case_popup(false);
                }
            } else if just_opened
                && !self.popup_suppressed_until_close
                && self.config.show_case_popup
                && self.popup_opened_at.is_none()
            {
                self.trigger_case_popup(false);
            }
        }

        // Only wake animations & repaint when battery/charging/in-ear state ACTUALLY changed!
        // Ignores duplicate 200ms BLE beacons -> 0.00% CPU & zero battery drain!
        if visual_changed {
            self.check_low_battery_toast();
            if let Some((vol, muted)) =
                get_airpods_volume_and_mute(&self.config.preferred_device_name)
            {
                self.state.airpods_volume = vol;
                self.state.airpods_muted = muted;
            }
            let snap = get_media_session_snapshot();
            self.state.media_playing = snap.playing;
            self.state.media_title = snap.title;
            self.state.media_artist = snap.artist;
            self.state.media_position_secs = snap.position_secs;
            self.state.media_duration_secs = snap.duration_secs;
            self.state.media_can_seek = snap.can_seek;

            self.update_tray_icon_if_changed();
            if self.popup_opened_at.is_some() {
                unsafe {
                    let _ = InvalidateRect(self.popup_hwnd, None, false);
                }
            }
            if self.main_visible {
                self.ui.wake_animations(800);
                self.ensure_anim_timer();
            }
        }
    }

    fn on_bridge_wake(&mut self) {
        while let Ok(msg) = self.bridge_rx.try_recv() {
            match msg {
                BridgeStatus::Connected => {
                    self.state.aap_bridge_connected = true;
                    // Re-apply the settings chosen in PodsControl; another (Apple) device may
                    // have changed them since. Sent after the handshake by the bridge worker.
                    if let Some(ref bridge) = self.aap_bridge {
                        for (id, data) in &self.config.aap_overrides {
                            bridge.set_control(*id, *data);
                        }
                    }
                }
                BridgeStatus::Disconnected => {
                    self.state.aap_bridge_connected = false;
                    self.aap_bridge = None;
                    self.state.aap_settings.clear();
                    self.state.device_info = None;
                    // No "stopped speaking" event will arrive any more: undo any ducking now.
                    self.process_conversation_ducking(false);
                }
                BridgeStatus::Event(ev) => {
                    self.state.last_updated = Some(Instant::now());
                    match ev {
                        AapEvent::Battery { left, right, case } => {
                            if let Some((lvl, chg)) = left {
                                self.state.left_battery = Some(lvl);
                                self.state.left_charging = chg;
                            }
                            if let Some((lvl, chg)) = right {
                                self.state.right_battery = Some(lvl);
                                self.state.right_charging = chg;
                            }
                            // Like the BLE path, keep the last case reading when the case
                            // stops reporting (it only does so while the buds are docked).
                            if let Some((lvl, chg)) = case {
                                self.state.case_battery = Some(lvl);
                                self.state.case_charging = chg;
                            }
                            self.check_low_battery_toast();
                            if let Some((vol, muted)) =
                                get_airpods_volume_and_mute(&self.config.preferred_device_name)
                            {
                                self.state.airpods_volume = vol;
                                self.state.airpods_muted = muted;
                            }
                            let snap = get_media_session_snapshot();
                            self.state.media_playing = snap.playing;
                            self.state.media_title = snap.title;
                            self.state.media_artist = snap.artist;
                            self.state.media_position_secs = snap.position_secs;
                            self.state.media_duration_secs = snap.duration_secs;
                            self.state.media_can_seek = snap.can_seek;

                            self.update_tray_icon_if_changed();
                        }
                        AapEvent::EarDetection {
                            primary_in_ear,
                            secondary_in_ear,
                        } => {
                            let (left, right) = if self.state.primary_is_left {
                                (primary_in_ear, secondary_in_ear)
                            } else {
                                (secondary_in_ear, primary_in_ear)
                            };
                            self.process_ear_detection(left, right);
                        }
                        AapEvent::ListeningModeChanged(mode) => {
                            self.state.listening_mode = mode;
                        }
                        AapEvent::ConversationAwarenessEnabled(on) => {
                            self.state.conversation_awareness = on;
                        }
                        AapEvent::ConversationSpeaking(speaking) => {
                            self.process_conversation_ducking(speaking);
                        }
                        AapEvent::ControlChanged { id, data } => {
                            self.state.aap_settings.apply(id, data);
                        }
                        AapEvent::DeviceInfo(info) => {
                            self.state.device_info = Some(info);
                        }
                    }
                }
            }
        }

        if self.main_visible {
            self.ui.wake_animations(600);
            self.ensure_anim_timer();
        }
    }

    fn process_ear_detection(&mut self, left_in_ear: bool, right_in_ear: bool) {
        // A bud currently charging/docked inside the closed case cannot be in-ear.
        let left_in_ear = left_in_ear && !self.state.left_charging;
        let right_in_ear = right_in_ear && !self.state.right_charging;
        self.state.left_in_ear = left_in_ear;
        self.state.right_in_ear = right_in_ear;
        let in_ear_count = (left_in_ear as u8) + (right_in_ear as u8);

        // Pause after `remove_to_pause_delay_ms` (0ms = instant on first packet!),
        // and resume immediately on the first packet when put back in ear (snappy!).
        let is_decreasing = self
            .prev_in_ear_count
            .map(|prev| in_ear_count < prev)
            .unwrap_or(false);

        // Require at least 2 consecutive confirming packets before pausing/switching on a drop
        // (eliminates random pauses from single stray/glitched BLE frames!)
        let stable_count = if is_decreasing {
            let hits = match self.pending_in_ear {
                Some((cand, count)) if cand == in_ear_count => count.saturating_add(1),
                _ => 1,
            };
            self.pending_in_ear = Some((in_ear_count, hits));
            let delay = Duration::from_millis(self.config.remove_to_pause_delay_ms as u64);
            let since = *self.pending_pause_since.get_or_insert_with(Instant::now);
            let elapsed = since.elapsed();
            // One packet can be a glitch: act on a second matching one, or once nothing has
            // contradicted the first for a moment (no further packet may ever arrive).
            let wait = if hits >= 2 {
                delay
            } else {
                delay.max(EAR_CONFIRM)
            };
            if elapsed >= wait {
                self.pending_pause_since = None;
                Some(in_ear_count)
            } else {
                // Re-check when the delay ends, even if no further packet arrives.
                let remaining = wait.saturating_sub(elapsed).as_millis().max(1) as u32;
                unsafe {
                    SetTimer(self.main_hwnd, TIMER_EAR_PAUSE, remaining + 10, None);
                }
                None
            }
        } else {
            self.pending_pause_since = None;
            self.pending_in_ear = Some((in_ear_count, 2));
            Some(in_ear_count)
        };

        let Some(confirmed_count) = stable_count else {
            return;
        };

        if let Some(prev_count) = self.prev_in_ear_count {
            if self.config.auto_ear_detection && self.state.connected_audio {
                let should_pause = if self.config.single_airpod_mode {
                    confirmed_count == 0 && prev_count > 0
                } else {
                    confirmed_count < prev_count
                };
                let should_resume = if self.config.single_airpod_mode {
                    confirmed_count > 0 && prev_count == 0
                } else {
                    confirmed_count > prev_count
                };

                if should_pause {
                    // Took AirPod(s) out -> ONLY set `paused_by_ear_detection = true` if
                    // media was ACTUALLY playing and WE paused it (never resume manually-paused media!).
                    let flag = self.paused_by_ear_detection.clone();
                    flag.store(false, std::sync::atomic::Ordering::Relaxed);
                    let filter = self.config.preferred_device_name.clone();
                    std::thread::spawn(move || {
                        let endpoints = list_audio_render_endpoints();
                        let filter_lower = filter.trim().to_lowercase();
                        let airpods_active = endpoints.iter().any(|ep| {
                            let n = ep.name.to_lowercase();
                            if !filter_lower.is_empty() {
                                n.contains(&filter_lower)
                            } else {
                                n.contains("airpods") || n.contains("beats")
                            }
                        });
                        if airpods_active && pause_media_if_playing() {
                            flag.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    });
                } else if should_resume {
                    let was_paused_by_us = self
                        .paused_by_ear_detection
                        .swap(false, std::sync::atomic::Ordering::Relaxed);
                    if !self.config.stay_paused_if_manual || was_paused_by_us {
                        std::thread::spawn(|| {
                            resume_media_if_paused();
                        });
                    }
                }
            }

            // Auto-switch Windows audio output between PC Speakers <-> AirPods on in-ear changes
            if self.config.auto_switch_audio_output {
                let filter = self.config.preferred_device_name.clone();
                let switch_to_speakers = if self.config.single_airpod_mode {
                    confirmed_count == 0 && prev_count > 0
                } else {
                    confirmed_count < prev_count
                };
                let switch_to_airpods = if self.config.single_airpod_mode {
                    confirmed_count > 0 && prev_count == 0
                } else {
                    confirmed_count > prev_count
                };
                if switch_to_speakers && self.state.connected_audio {
                    std::thread::spawn(move || {
                        let _ = switch_to_non_airpods_output(&filter);
                    });
                } else if switch_to_airpods {
                    std::thread::spawn(move || {
                        let _ = connect_and_switch_to_airpods(&filter);
                    });
                }
            }
        }
        self.prev_in_ear_count = Some(confirmed_count);
    }

    fn process_conversation_ducking(&mut self, speaking: bool) {
        self.state.conversation_speaking_active = speaking;
        if !self.config.conversation_volume_ducking {
            return;
        }
        if speaking {
            if self.saved_pre_duck_volume.is_none() {
                if let Some(cur) = get_master_volume() {
                    if cur > 0.18 {
                        self.saved_pre_duck_volume = Some(cur);
                        set_master_volume(0.15);
                    }
                }
            }
        } else if let Some(prev) = self.saved_pre_duck_volume.take() {
            set_master_volume(prev);
        }
    }

    fn refresh_audio_and_paired_status(&mut self, refresh_ports: bool) {
        self.last_audio_query = Instant::now();
        let was_connected = self.state.connected_audio;

        if let Some(paired) = query_paired_airpods(&self.config.preferred_device_name) {
            // Strip Windows' "- Find My" / "- Zoek mijn" suffix so the title fits cleanly
            let clean_name = paired
                .name
                .replace(" - Find My", "")
                .replace(" - Zoek mijn", "")
                .trim()
                .to_string();
            self.state.device_name = clean_name;
            self.state.connected_audio = paired.is_connected;
        }
        if self.connection_watch.is_none() {
            self.connection_watch = win_integration::watch_airpods_connection(
                &self.config.preferred_device_name,
                self.main_hwnd.0 as isize,
                WM_CONNECTION_CHANGED,
            );
        }

        self.audio_endpoints = list_audio_render_endpoints();
        let filter = self.config.preferred_device_name.trim().to_lowercase();
        self.state.is_default_output = self.audio_endpoints.iter().any(|ep| {
            let n = ep.name.to_lowercase();
            let matches = if !filter.is_empty() {
                n.contains(&filter)
            } else {
                n.contains("airpods") || n.contains("beats")
            };
            ep.is_default && matches
        });

        if self.state.is_default_output {
            self.state.connected_audio = true;
        }

        if refresh_ports {
            self.serial_ports = AapSerialBridge::available_ports();
        }

        if !was_connected && self.state.connected_audio {
            // Auto-attach to Protected Local HCI Proxy or MagicAAP when AirPods connect!
            if self.aap_bridge.is_none() {
                self.aap_bridge = AapSerialBridge::connect_named_pipe(
                    self.bridge_tx.clone(),
                    self.main_hwnd.0 as isize,
                    WM_BRIDGE_WAKE,
                )
                .or_else(|| {
                    AapSerialBridge::connect_magicaap(
                        self.bridge_tx.clone(),
                        self.main_hwnd.0 as isize,
                        WM_BRIDGE_WAKE,
                    )
                });
            }
            if self.config.auto_switch_audio_output && !self.state.is_default_output {
                let _ = connect_and_switch_to_airpods(&self.config.preferred_device_name);
                self.audio_endpoints = list_audio_render_endpoints();
                self.state.is_default_output = true;
            }
            if self.config.show_case_popup && !self.main_visible && self.popup_opened_at.is_none() {
                self.trigger_case_popup(true);
            }
        }

        if let Some((vol, muted)) = get_airpods_volume_and_mute(&self.config.preferred_device_name)
        {
            self.state.airpods_volume = vol;
            self.state.airpods_muted = muted;
        }
        let snap = get_media_session_snapshot();
        self.state.media_playing = snap.playing;
        self.state.media_title = snap.title;
        self.state.media_artist = snap.artist;
        self.state.media_position_secs = snap.position_secs;
        self.state.media_duration_secs = snap.duration_secs;
        self.state.media_can_seek = snap.can_seek;

        self.update_tray_icon_if_changed();
    }

    /// Starts BLE scanning again if it isn't running; schedules another try if that fails.
    fn ensure_ble_scanner(&mut self) {
        if self.ble_scanner.as_ref().is_some_and(|s| s.is_running()) {
            unsafe {
                let _ = KillTimer(self.main_hwnd, TIMER_BLE_RETRY);
            }
            return;
        }
        self.ble_scanner = None;
        self.ble_scanner = SafeBleScanner::start(
            self.ble_tx.clone(),
            self.main_hwnd.0 as isize,
            WM_BLE_WAKE,
            WM_BLE_STOPPED,
        )
        .ok();
        unsafe {
            if self.ble_scanner.is_some() {
                let _ = KillTimer(self.main_hwnd, TIMER_BLE_RETRY);
            } else {
                SetTimer(self.main_hwnd, TIMER_BLE_RETRY, BLE_RETRY_MS, None);
            }
        }
    }

    fn redraw_main(&self) {
        if self.main_visible {
            unsafe {
                let _ = InvalidateRect(self.main_hwnd, None, false);
            }
        }
    }

    fn check_for_updates(&mut self, user_initiated: bool) {
        // Background checks stay quiet; only one the user asked for shows "Checking".
        if user_initiated || self.ui.update_user_checked {
            self.ui.update_status = ui::UpdateUiStatus::Checking;
        }
        self.redraw_main();
        updater::check_in_background(
            self.update_tx.clone(),
            self.main_hwnd.0 as isize,
            WM_UPDATE_WAKE,
            user_initiated,
        );
    }

    fn on_update_wake(&mut self) {
        while let Ok((status, user_initiated)) = self.update_rx.try_recv() {
            match status {
                updater::UpdateStatus::Available(tag) => {
                    let first_notice = self.available_update.as_deref() != Some(tag.as_str());
                    if first_notice || user_initiated {
                        send_toast(
                            &format!("PodsControl {tag} is available"),
                            "Install it from Settings, or right-click the tray icon.",
                        );
                    }
                    self.ui.update_status = ui::UpdateUiStatus::Available(tag.clone());
                    self.available_update = Some(tag);
                }
                updater::UpdateStatus::UpToDate => {
                    self.available_update = None;
                    self.ui.update_status = ui::UpdateUiStatus::UpToDate;
                    if user_initiated {
                        send_toast(
                            "PodsControl is up to date",
                            &format!(
                                "You have the latest version ({}).",
                                updater::CURRENT_VERSION
                            ),
                        );
                    }
                }
                updater::UpdateStatus::Failed => {
                    // A failed background check keeps whatever the card showed before.
                    if user_initiated
                        || self.ui.update_user_checked
                        || self.ui.update_status == ui::UpdateUiStatus::Checking
                    {
                        self.ui.update_status = ui::UpdateUiStatus::Failed;
                    }
                    if user_initiated {
                        send_toast(
                            "Couldn't check for updates",
                            "Check your internet connection and try again.",
                        );
                    }
                }
            }
        }
        self.redraw_main();
    }

    /// Runs `update.ps1` from the install folder in a visible PowerShell window, or opens the
    /// releases page when the script isn't there (for example a bare exe without the ZIP).
    fn install_update(&self) {
        let script = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("update.ps1")))
            .filter(|p| p.exists());
        let launched = script.is_some_and(|script| {
            std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(script)
                .spawn()
                .is_ok()
        });
        if !launched {
            let url = windows::core::HSTRING::from(updater::RELEASES_URL);
            unsafe {
                ShellExecuteW(
                    self.main_hwnd,
                    w!("open"),
                    &url,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
                );
            }
        }
    }

    fn check_low_battery_toast(&mut self) {
        if !self.config.low_battery_notifications {
            return;
        }
        if let Some(lowest) = self.state.lowest_bud_battery() {
            let charging = self.state.left_charging && self.state.right_charging;
            if lowest <= self.config.low_battery_threshold && !charging {
                if !self.low_battery_notified {
                    self.low_battery_notified = true;
                    let title = format!("{} Battery Low ({}%)", self.state.device_name, lowest);
                    std::thread::spawn(move || {
                        send_toast(&title, "Place your AirPods in the charging case soon.");
                    });
                }
            } else if lowest > self.config.low_battery_threshold + 5 {
                self.low_battery_notified = false;
            }
        }
    }

    fn execute_actions(&mut self, actions: Vec<UiAction>) {
        for act in actions {
            match act {
                UiAction::StartWindowDrag => unsafe {
                    let _ = ReleaseCapture();
                    let _ = PostMessageW(
                        self.main_hwnd,
                        WM_NCLBUTTONDOWN,
                        WPARAM(HTCAPTION as usize),
                        LPARAM(0),
                    );
                },
                UiAction::ToggleConnectAudio => {
                    if self.state.is_default_output {
                        let _ = switch_to_non_airpods_output(&self.config.preferred_device_name);
                    } else {
                        let _ = connect_and_switch_to_airpods(&self.config.preferred_device_name);
                    }
                    self.refresh_audio_and_paired_status(false);
                    self.ui.wake_animations(800);
                    self.ensure_anim_timer();
                }
                UiAction::SelectAudioEndpoint(id) => {
                    let _ = set_default_audio_endpoint(&id);
                    self.refresh_audio_and_paired_status(false);
                    self.ui.wake_animations(600);
                    self.ensure_anim_timer();
                }
                UiAction::SetAirPodsVolume(vol) => {
                    let clamped = vol.clamp(0.0, 1.0);
                    self.state.airpods_volume = clamped;
                    if self.state.airpods_muted && clamped > 0.0 {
                        self.state.airpods_muted = false;
                        set_airpods_mute(&self.config.preferred_device_name, false);
                    }
                    set_airpods_volume(&self.config.preferred_device_name, clamped);
                    unsafe {
                        let _ = InvalidateRect(self.main_hwnd, None, false);
                    }
                }
                UiAction::ToggleAirPodsMute => {
                    let next = !self.state.airpods_muted;
                    self.state.airpods_muted = next;
                    set_airpods_mute(&self.config.preferred_device_name, next);
                    unsafe {
                        let _ = InvalidateRect(self.main_hwnd, None, false);
                    }
                }
                UiAction::ToggleMediaPlayPause => {
                    self.state.media_playing = !self.state.media_playing;
                    std::thread::spawn(|| {
                        toggle_media_play_pause();
                    });
                    unsafe {
                        let _ = InvalidateRect(self.main_hwnd, None, false);
                    }
                }
                UiAction::MediaNextTrack => {
                    std::thread::spawn(|| {
                        media_next_track();
                    });
                }
                UiAction::MediaPrevTrack => {
                    std::thread::spawn(|| {
                        media_previous_track();
                    });
                }
                UiAction::SeekMediaFraction(frac) => {
                    let clamped = frac.clamp(0.0, 1.0);
                    if self.state.media_duration_secs > 1.0 {
                        self.state.media_position_secs = clamped * self.state.media_duration_secs;
                    }
                    std::thread::spawn(move || {
                        media_seek_fraction(clamped);
                    });
                    unsafe {
                        let _ = InvalidateRect(self.main_hwnd, None, false);
                    }
                }
                UiAction::SetListeningMode(mode) => {
                    self.state.listening_mode = mode;
                    if let Some(ref bridge) = self.aap_bridge {
                        bridge.set_listening_mode(mode);
                    }
                    self.ui.wake_animations(700);
                    self.ensure_anim_timer();
                }
                UiAction::SetAapControl(id, data) => {
                    if let Some(ref bridge) = self.aap_bridge {
                        bridge.set_control(id, data);
                        // Show the change straight away; the AirPods echo the new value back.
                        self.state.aap_settings.apply(id, data);
                        self.config.aap_overrides.insert(id, data);
                        self.config.save();
                    }
                    self.ui.wake_animations(400);
                    self.ensure_anim_timer();
                }
                UiAction::SetConversationAwareness(enabled) => {
                    self.state.conversation_awareness = enabled;
                    if let Some(ref bridge) = self.aap_bridge {
                        bridge.set_conversation_awareness(enabled);
                    }
                    self.ui.wake_animations(500);
                    self.ensure_anim_timer();
                }
                UiAction::TriggerTestPopup => {
                    self.trigger_case_popup(true);
                }
                UiAction::CycleSerialPort => {
                    self.serial_ports = AapSerialBridge::available_ports();
                    if !self.serial_ports.is_empty() {
                        let next_idx = self
                            .serial_ports
                            .iter()
                            .position(|p| p == &self.config.aap_serial_port)
                            .map(|i| (i + 1) % self.serial_ports.len())
                            .unwrap_or(0);
                        self.config.aap_serial_port = self.serial_ports[next_idx].clone();
                        self.config.save();
                    }
                }
                UiAction::ToggleSerialBridge => {
                    if self.state.aap_bridge_connected {
                        if let Some(b) = self.aap_bridge.take() {
                            b.disconnect();
                        }
                        self.state.aap_bridge_connected = false;
                    } else {
                        self.aap_bridge = AapSerialBridge::connect_named_pipe(
                            self.bridge_tx.clone(),
                            self.main_hwnd.0 as isize,
                            WM_BRIDGE_WAKE,
                        )
                        .or_else(|| {
                            AapSerialBridge::connect_magicaap(
                                self.bridge_tx.clone(),
                                self.main_hwnd.0 as isize,
                                WM_BRIDGE_WAKE,
                            )
                        })
                        .or_else(|| {
                            if !self.config.aap_serial_port.is_empty() {
                                AapSerialBridge::connect(
                                    self.config.aap_serial_port.clone(),
                                    self.bridge_tx.clone(),
                                    self.main_hwnd.0 as isize,
                                    WM_BRIDGE_WAKE,
                                )
                            } else {
                                None
                            }
                        });
                    }
                }
                UiAction::RefreshVolume => {
                    if let Some((vol, muted)) =
                        get_airpods_volume_and_mute(&self.config.preferred_device_name)
                    {
                        self.state.airpods_volume = vol;
                        self.state.airpods_muted = muted;
                    }
                    let snap = get_media_session_snapshot();
                    self.state.media_playing = snap.playing;
                    self.state.media_title = snap.title;
                    self.state.media_artist = snap.artist;
                    self.state.media_position_secs = snap.position_secs;
                    self.state.media_duration_secs = snap.duration_secs;
                    self.state.media_can_seek = snap.can_seek;
                    unsafe {
                        let _ = InvalidateRect(self.main_hwnd, None, false);
                    }
                }
                UiAction::RefreshAudioEndpoints => {
                    self.refresh_audio_and_paired_status(true);
                }
                // The Updates card shows the result, so no toast for "up to date". GitHub
                // usually answers within a moment, so "Checking" is held briefly: otherwise
                // "Up to date" -> "Up to date" looks like the click did nothing.
                UiAction::CheckForUpdates => {
                    self.ui.update_checking_until =
                        Some(Instant::now() + Duration::from_millis(UPDATE_MIN_CHECKING_MS as u64));
                    self.ui.update_user_checked = true;
                    unsafe {
                        SetTimer(
                            self.main_hwnd,
                            TIMER_UPDATE_SHOWN,
                            UPDATE_MIN_CHECKING_MS,
                            None,
                        );
                    }
                    self.check_for_updates(false);
                }
                UiAction::InstallUpdate => self.install_update(),
                UiAction::OpenBuildCommit => {
                    if let Some(url) = updater::build_commit_url() {
                        let url = windows::core::HSTRING::from(url);
                        unsafe {
                            ShellExecuteW(
                                self.main_hwnd,
                                w!("open"),
                                &url,
                                PCWSTR::null(),
                                PCWSTR::null(),
                                windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
                            );
                        }
                    }
                }
                UiAction::SaveConfig => {
                    self.config.save();
                    self.config.sync_startup_registry();
                    self.reregister_hotkeys();
                    self.apply_glass_appearance();
                    self.apply_keep_on_top();
                    self.ui.wake_animations(500);
                    self.ensure_anim_timer();
                }
                UiAction::HideToTray => {
                    self.hide_main_flyout();
                }
                UiAction::QuitApp => unsafe {
                    PostQuitMessage(0);
                },
            }
        }
    }

    fn show_tray_context_menu(&mut self) {
        let playing = is_media_playing();
        self.state.media_playing = playing;
        if let Some((vol, muted)) = get_airpods_volume_and_mute(&self.config.preferred_device_name)
        {
            self.state.airpods_volume = vol;
            self.state.airpods_muted = muted;
        }
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_OPEN, w!("Open PodsControl"));
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                MENU_PLAY_PAUSE,
                if playing {
                    w!("Pause Media")
                } else {
                    w!("Play Media")
                },
            );
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_PREV_TRACK, w!("Previous Track"));
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_NEXT_TRACK, w!("Next Track"));
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                MENU_MUTE,
                if self.state.airpods_muted {
                    w!("Unmute AirPods")
                } else {
                    w!("Mute AirPods")
                },
            );
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                MENU_CONNECT,
                w!("Connect / Switch Audio Output"),
            );
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                MENU_POPUP,
                w!("Preview Continuity Case Sheet"),
            );
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            let update_label = match &self.available_update {
                Some(tag) => windows::core::HSTRING::from(format!("Install Update ({tag})")),
                None => windows::core::HSTRING::from("Check for Updates"),
            };
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_UPDATE, &update_label);
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_QUIT, w!("Quit PodsControl"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.main_hwnd);

            let cmd = TrackPopupMenu(
                hmenu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                pt.x,
                pt.y,
                0,
                self.main_hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);

            match cmd.0 as usize {
                MENU_OPEN => self.show_main_flyout(),
                MENU_PLAY_PAUSE => self.execute_actions(vec![UiAction::ToggleMediaPlayPause]),
                MENU_PREV_TRACK => self.execute_actions(vec![UiAction::MediaPrevTrack]),
                MENU_NEXT_TRACK => self.execute_actions(vec![UiAction::MediaNextTrack]),
                MENU_MUTE => self.execute_actions(vec![UiAction::ToggleAirPodsMute]),
                MENU_CONNECT => self.execute_actions(vec![UiAction::ToggleConnectAudio]),
                MENU_POPUP => self.trigger_case_popup(true),
                MENU_UPDATE => {
                    if self.available_update.is_some() {
                        self.install_update();
                    } else {
                        self.check_for_updates(true);
                    }
                }
                MENU_QUIT => PostQuitMessage(0),
                _ => {}
            }
        }
    }

    fn shutdown_cleanup(&mut self) {
        if let Some(prev) = self.saved_pre_duck_volume.take() {
            set_master_volume(prev);
        }
        unsafe {
            let _ = UnregisterHotKey(self.main_hwnd, HK_TOGGLE_UI);
            let _ = UnregisterHotKey(self.main_hwnd, HK_CONNECT_AUDIO);
            let _ = UnregisterHotKey(self.main_hwnd, HK_CYCLE_ANC);

            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.main_hwnd,
                uID: 1,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if let Some(ic) = self.current_hicon.take() {
                if !ic.is_invalid() {
                    let _ = DestroyIcon(ic);
                }
            }
            if let Some(big) = self.current_taskbar_hicon.take() {
                if !big.is_invalid() {
                    let _ = DestroyIcon(big);
                }
            }
            let _ = DestroyWindow(self.popup_hwnd);
            let _ = DestroyWindow(self.main_hwnd);
        }
    }
}

// ============================================================================
// Win32 Window Procedures (`main_wnd_proc` & `popup_wnd_proc`)
// ============================================================================

#[inline]
fn lparam_to_dip(hwnd: HWND, lparam: LPARAM) -> (f32, f32) {
    let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
    let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let dpi = unsafe { GetDpiForWindow(hwnd).max(96) as f32 };
    (x_px * 96.0 / dpi, y_px * 96.0 / dpi)
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = TASKBAR_CREATED_MSG.load(std::sync::atomic::Ordering::Relaxed);
    if taskbar_created != 0 && msg == taskbar_created {
        APP.with(|cell| {
            if let Some(ref mut app) = cell
                .try_borrow_mut()
                .ok()
                .as_deref_mut()
                .and_then(|o| o.as_mut())
            {
                app.readd_tray_icon();
            }
        });
        return LRESULT(0);
    }

    match msg {
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let id = (wparam.0 & 0xFFFF) as u32;
            if code == THBN_CLICKED {
                APP.with(|cell| {
                    if let Some(ref mut app) = cell
                        .try_borrow_mut()
                        .ok()
                        .as_deref_mut()
                        .and_then(|o| o.as_mut())
                    {
                        match id {
                            THB_PREV => {
                                media_previous_track();
                            }
                            THB_PLAY_PAUSE => {
                                toggle_media_play_pause();
                                app.state.media_playing = !app.state.media_playing;
                                app.sync_taskbar_play_button();
                                let _ = InvalidateRect(app.main_hwnd, None, false);
                            }
                            THB_NEXT => {
                                media_next_track();
                            }
                            _ => {}
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.paint_main();
                }
            });
            LRESULT(0)
        }
        WM_MOVE => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if app.main_visible {
                        app.backdrop_dirty = true;
                        let _ = InvalidateRect(app.main_hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_ANIM => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.on_anim_tick();
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_UPDATE_PERIODIC => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    // Not while a manual check is showing its result.
                    if !app.ui.update_user_checked {
                        app.check_for_updates(false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_HOVER_TEXT => {
            let _ = KillTimer(hwnd, TIMER_HOVER_TEXT);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_SNIP_WATCH => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.on_snip_watch_tick();
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_UPDATE_SHOWN => {
            let _ = KillTimer(hwnd, TIMER_UPDATE_SHOWN);
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.redraw_main();
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_BLE_RETRY => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.ensure_ble_scanner();
                }
            });
            LRESULT(0)
        }
        WM_BLE_STOPPED => {
            // The watcher stopped on its own (Bluetooth off, sleep, adapter reset). Retry
            // shortly instead of restarting immediately, which would just fail again.
            let _ = SetTimer(hwnd, TIMER_BLE_RETRY, BLE_RETRY_MS, None);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_EAR_PAUSE => {
            let _ = KillTimer(hwnd, TIMER_EAR_PAUSE);
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if app.pending_pause_since.is_some() {
                        let (l, r) = (app.state.left_in_ear, app.state.right_in_ear);
                        app.process_ear_detection(l, r);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_ULTRA_BG => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if !app.main_visible
                        || !app.uses_refracted_layered_glass()
                        || app.config.glass_quality != config::GlassQuality::Ultra
                    {
                        let _ = KillTimer(app.main_hwnd, TIMER_ULTRA_BG);
                        app.ultra_pending_paint = false;
                    } else if !app.ultra_pending_paint && !app.ui.mouse_down && !app.timer_armed {
                        // Fast memcmp probe: ONLY invalidate & redraw if desktop pixels behind
                        // the window actually changed! Static screen = ~0% CPU even on Ultra!
                        let changed = if let (Some(ref surf), Some(ref mut fx)) =
                            (&app.main_rt, &mut app.main_fx)
                        {
                            fx.poll_backdrop_changed(app.main_hwnd, surf.px_w(), surf.px_h())
                        } else {
                            true
                        };
                        if changed {
                            app.ultra_pending_paint = true;
                            app.backdrop_dirty = true;
                            let _ = InvalidateRect(app.main_hwnd, None, false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_VOL_SYNC => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if !app.main_visible {
                        let _ = KillTimer(app.main_hwnd, TIMER_VOL_SYNC);
                    } else {
                        if glass_theme::poll_reload() {
                            app.backdrop_dirty = true;
                            let _ = InvalidateRect(app.main_hwnd, None, false);
                            if app.popup_opened_at.is_some() {
                                let _ = InvalidateRect(app.popup_hwnd, None, false);
                            }
                        }
                        if matches!(
                            app.ui.active_tab,
                            ui::ActiveTab::Overview | ui::ActiveTab::AudioOutput
                        ) && !app.ui.mouse_down
                        {
                            let mut changed = false;
                            if let Some((vol, muted)) =
                                get_airpods_volume_and_mute(&app.config.preferred_device_name)
                            {
                                if (app.state.airpods_volume - vol).abs() > 0.005
                                    || app.state.airpods_muted != muted
                                {
                                    app.state.airpods_volume = vol;
                                    app.state.airpods_muted = muted;
                                    changed = true;
                                }
                            }
                            let snap = get_media_session_snapshot();
                            if app.state.media_playing != snap.playing
                                || app.state.media_title != snap.title
                                || app.state.media_artist != snap.artist
                                || (app.state.media_position_secs - snap.position_secs).abs() > 0.4
                                || (app.state.media_duration_secs - snap.duration_secs).abs() > 0.4
                                || app.state.media_can_seek != snap.can_seek
                            {
                                app.state.media_playing = snap.playing;
                                app.state.media_title = snap.title;
                                app.state.media_artist = snap.artist;
                                app.state.media_position_secs = snap.position_secs;
                                app.state.media_duration_secs = snap.duration_secs;
                                app.state.media_can_seek = snap.can_seek;
                                changed = true;
                            }
                            if changed {
                                app.sync_taskbar_play_button();
                                let _ = InvalidateRect(app.main_hwnd, None, false);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (mx, my) = lparam_to_dip(hwnd, lparam);
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if !app.tracking_mouse_main {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                        app.tracking_mouse_main = true;
                    }
                    let mut actions = Vec::new();
                    let needs_anim =
                        app.ui
                            .on_mouse_move(mx, my, &app.state, &mut app.config, &mut actions);
                    if needs_anim {
                        let delay = ui::HOVER_TEXT_DELAY.as_millis() as u32 + 20;
                        SetTimer(hwnd, TIMER_HOVER_TEXT, delay, None);
                    }
                    if needs_anim || !actions.is_empty() {
                        app.ensure_anim_timer();
                        if app.ui.mouse_down {
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                    if !actions.is_empty() {
                        app.execute_actions(actions);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.tracking_mouse_main = false;
                    app.ui.on_mouse_leave();
                    app.ensure_anim_timer();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = SetCapture(hwnd);
            let (mx, my) = lparam_to_dip(hwnd, lparam);
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    let mut actions = Vec::new();
                    let endpoints = app.audio_endpoints.clone();
                    let ports = app.serial_ports.clone();
                    let st = app.state.clone();
                    app.ui.on_left_down(
                        mx,
                        my,
                        &st,
                        &mut app.config,
                        &endpoints,
                        &ports,
                        &mut actions,
                    );
                    if !actions.is_empty() {
                        app.execute_actions(actions);
                    }
                    // Step & paint immediately on click (0ms first-frame latency instead of waiting for next timer!)
                    app.ui.step_physics(&app.state, &app.config);
                    app.ensure_anim_timer();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.ui.on_mouse_up();
                    app.ensure_anim_timer();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let (mx, my) = (pt.x as f32 * 96.0 / dpi, pt.y as f32 * 96.0 / dpi);
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    let mut actions = Vec::new();
                    app.ui.on_mouse_wheel(
                        mx,
                        my,
                        delta,
                        &app.state,
                        &app.audio_endpoints,
                        &mut actions,
                    );
                    app.execute_actions(actions);
                    app.ensure_anim_timer();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_TRAYICON => {
            let event_code = (lparam.0 & 0xFFFF) as u32;
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if event_code == WM_LBUTTONUP {
                        if app.main_visible {
                            app.hide_main_flyout();
                        } else {
                            app.show_main_flyout();
                        }
                    } else if event_code == WM_RBUTTONUP {
                        app.show_tray_context_menu();
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam.0 as u32;
            let mut handled = false;
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if app.ui.listening_keybind.is_some() {
                        let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                        let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                        let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                        let win = (GetKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0
                            || (GetKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0;
                        let mut actions = Vec::new();
                        handled = app.ui.on_key_pressed(
                            ctrl,
                            alt,
                            shift,
                            win,
                            vk,
                            &mut app.config,
                            &mut actions,
                        );
                        if !actions.is_empty() {
                            app.execute_actions(actions);
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_HOTKEY => {
            let hk_id = wparam.0 as i32;
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    match hk_id {
                        HK_TOGGLE_UI => {
                            if app.main_visible {
                                app.hide_main_flyout();
                            } else {
                                app.show_main_flyout();
                            }
                        }
                        HK_CONNECT_AUDIO => {
                            app.execute_actions(vec![UiAction::ToggleConnectAudio]);
                        }
                        HK_CYCLE_ANC
                            if app.state.aap_bridge_connected && app.state.model.supports_anc() =>
                        {
                            let next = app
                                .state
                                .listening_mode
                                .next_cycle(app.state.model.supports_adaptive_and_conversation());
                            app.execute_actions(vec![UiAction::SetListeningMode(next)]);
                        }
                        _ => {}
                    }
                }
            });
            LRESULT(0)
        }
        WM_BLE_WAKE => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.on_ble_wake();
                }
            });
            LRESULT(0)
        }
        WM_BRIDGE_WAKE => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.on_bridge_wake();
                }
            });
            LRESULT(0)
        }
        WM_CONNECTION_CHANGED => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.refresh_audio_and_paired_status(false);
                    if wparam.0 != 0 {
                        // Newly connected: start ear detection from a fresh baseline, so stale
                        // state from before the disconnect can't look like a bud being removed.
                        // (On disconnect the state is kept, so a pending pause still completes.)
                        app.prev_in_ear_count = None;
                        app.pending_pause_since = None;
                        // Bluetooth is clearly up again; don't wait for the retry timer.
                        app.ensure_ble_scanner();
                    }
                    app.update_tray_icon_if_changed();
                    if app.main_visible {
                        app.ui.wake_animations(400);
                        app.ensure_anim_timer();
                    }
                }
            });
            LRESULT(0)
        }
        WM_UPDATE_WAKE => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.on_update_wake();
                }
            });
            LRESULT(0)
        }
        WM_SHOW_EXISTING => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.show_main_flyout();
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.main_rt = None;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_SYSCOMMAND => {
            let cmd = wparam.0 & 0xFFF0;
            match cmd {
                SYSMENU_PLAY_PAUSE => {
                    APP.with(|cell| {
                        if let Some(ref mut app) = cell
                            .try_borrow_mut()
                            .ok()
                            .as_deref_mut()
                            .and_then(|o| o.as_mut())
                        {
                            app.execute_actions(vec![UiAction::ToggleMediaPlayPause]);
                        }
                    });
                    LRESULT(0)
                }
                SYSMENU_MUTE => {
                    APP.with(|cell| {
                        if let Some(ref mut app) = cell
                            .try_borrow_mut()
                            .ok()
                            .as_deref_mut()
                            .and_then(|o| o.as_mut())
                        {
                            app.execute_actions(vec![UiAction::ToggleAirPodsMute]);
                        }
                    });
                    LRESULT(0)
                }
                SYSMENU_CONNECT => {
                    APP.with(|cell| {
                        if let Some(ref mut app) = cell
                            .try_borrow_mut()
                            .ok()
                            .as_deref_mut()
                            .and_then(|o| o.as_mut())
                        {
                            app.execute_actions(vec![UiAction::ToggleConnectAudio]);
                        }
                    });
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_CLOSE => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.hide_main_flyout();
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        other => {
            let mut handled_tbc = false;
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if app.taskbar_btn_created_msg != 0 && other == app.taskbar_btn_created_msg {
                        app.thb_added = false;
                        app.install_taskbar_media_buttons();
                        handled_tbc = true;
                    }
                }
            });
            if handled_tbc {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOVE => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if app.popup_opened_at.is_some() {
                        app.popup_backdrop_dirty = true;
                        let _ = InvalidateRect(app.popup_hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.paint_popup();
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (mx, my) = lparam_to_dip(hwnd, lparam);
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if !app.tracking_mouse_popup {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                        app.tracking_mouse_popup = true;
                    }
                    let close_btn = RectF::new(POPUP_W - 36.0, 12.0, 24.0, 24.0);
                    let prev_hov = app
                        .popup_mouse
                        .map(|(px, py)| close_btn.contains(px, py))
                        .unwrap_or(false);
                    let next_hov = close_btn.contains(mx, my);
                    app.popup_mouse = Some((mx, my));
                    if prev_hov != next_hov {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    app.tracking_mouse_popup = false;
                    app.popup_mouse = None;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (mx, my) = lparam_to_dip(hwnd, lparam);
            let mut start_drag = false;
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    let close_btn = RectF::new(POPUP_W - 42.0, 10.0, 32.0, 32.0);
                    if close_btn.contains(mx, my) {
                        app.dismiss_case_popup(true);
                    } else {
                        // Allow dragging the Continuity Case Popup freely anywhere on screen!
                        start_drag = true;
                        // Extend auto-dismiss timer while user is interacting with the popup
                        app.popup_opened_at = Some(Instant::now());
                    }
                }
            });
            if start_drag {
                let _ = ReleaseCapture();
                let _ = PostMessageW(
                    hwnd,
                    WM_NCLBUTTONDOWN,
                    WPARAM(HTCAPTION as usize),
                    LPARAM(0),
                );
            }
            LRESULT(0)
        }
        other => {
            let mut handled_tbc = false;
            APP.with(|cell| {
                if let Some(ref mut app) = cell
                    .try_borrow_mut()
                    .ok()
                    .as_deref_mut()
                    .and_then(|o| o.as_mut())
                {
                    if app.taskbar_btn_created_msg != 0 && other == app.taskbar_btn_created_msg {
                        app.thb_added = false;
                        app.install_taskbar_media_buttons();
                        handled_tbc = true;
                    }
                }
            });
            if handled_tbc {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }
}

fn write_wide_tip(buf: &mut [u16], text: &str) {
    buf.fill(0);
    for (i, ch) in text.encode_utf16().take(buf.len() - 1).enumerate() {
        buf[i] = ch;
    }
}
