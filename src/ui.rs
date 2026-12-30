//! Apple iOS 26 "Liquid Glass" Control Center & Continuity Popup UI (`Direct2D` + `Spring` Physics).
//!
//! Zero external GUI crates, zero emojis, subpixel `Segoe UI Variable` typography,
//! cursor-reactive specular glass cards, interactive Control Center Bento tiles, and tactile capsule sliders.

use crate::config::{AppConfig, GlassQuality, GlassStyle, Keybind};
use crate::d2d_canvas::{col, lerp_col, pt, AlignH, D2DPainter, RectF, Spring, TextStyle};
use crate::protocol::{AirPodsState, ListeningMode};
use crate::win_integration::AudioEndpointInfo;
use std::cell::Cell;
use std::time::{Duration, Instant};

mod controls;
mod settings;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP};

pub const MAIN_W: f32 = 368.0;
/// Tallest the window gets; longer tabs scroll.
pub const MAIN_H: f32 = 540.0;

pub const POPUP_W: f32 = 296.0;
pub const POPUP_H: f32 = 252.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Overview = 0,
    Controls = 1,
    AudioOutput = 2,
    Settings = 3,
}

impl ActiveTab {
    fn label(self) -> &'static str {
        match self {
            ActiveTab::Overview => "AirPods",
            ActiveTab::Controls => "Controls",
            ActiveTab::AudioOutput => "Audio",
            ActiveTab::Settings => "Settings",
        }
    }
}

/// Tabs shown in the bar. Controls only appears when it has something to show.
/// Animation phase of a still frame.
const PARKED_PHASE: f32 = 0.65;

/// The tab bar below the header.
const NAVBAR: RectF = RectF {
    x: 14.0,
    y: 58.0,
    w: MAIN_W - 28.0,
    h: 32.0,
};

fn visible_tabs(state: &AirPodsState) -> Vec<ActiveTab> {
    let mut tabs = vec![ActiveTab::Overview];
    if controls::controls_available(state) {
        tabs.push(ActiveTab::Controls);
    }
    tabs.extend([ActiveTab::AudioOutput, ActiveTab::Settings]);
    tabs
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeybindSlot {
    ToggleUi,
    ConnectAudio,
    CycleAnc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragSlider {
    LowBattery,
    MinRssi,
    OverviewVolume,
    MediaSeek,
    RemoveToPauseDelay,
    AdaptiveLevel,
    GlassTransparency,
    GlassBlur,
    GlassDistortion,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum UiAction {
    StartWindowDrag,
    ToggleConnectAudio,
    SelectAudioEndpoint(String),
    SetAirPodsVolume(f32),
    ToggleAirPodsMute,
    ToggleMediaPlayPause,
    MediaNextTrack,
    MediaPrevTrack,
    SeekMediaFraction(f32),
    SetListeningMode(ListeningMode),
    SetConversationAwareness(bool),
    /// Change an AirPods setting over AAP and remember it (`protocol::control` id, value).
    SetAapControl(u8, [u8; 4]),
    TriggerTestPopup,
    #[allow(dead_code)]
    CycleSerialPort,
    ToggleSerialBridge,
    RefreshVolume,
    RefreshAudioEndpoints,
    CheckForUpdates,
    InstallUpdate,
    /// Open the commit this build was made from on GitHub.
    OpenBuildCommit,
    SaveConfig,
    HideToTray,
    QuitApp,
}

/// What the Settings tab's Updates card shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateUiStatus {
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Failed,
}

// ============================================================================
// Apple iOS 26 Color System
// ============================================================================
const IOS_BLUE: D2D1_COLOR_F = col(10, 132, 255, 1.0);
const IOS_BLUE_LIGHT: D2D1_COLOR_F = col(72, 168, 255, 1.0);
const IOS_GREEN: D2D1_COLOR_F = col(48, 209, 88, 1.0);
const IOS_MINT: D2D1_COLOR_F = col(92, 230, 168, 1.0);
const IOS_CYAN: D2D1_COLOR_F = col(100, 210, 255, 1.0);
const IOS_AMBER: D2D1_COLOR_F = col(255, 214, 10, 1.0);
const IOS_ORANGE: D2D1_COLOR_F = col(255, 159, 10, 1.0);
const IOS_CORAL: D2D1_COLOR_F = col(255, 69, 58, 1.0);

const TXT_PRIMARY: D2D1_COLOR_F = col(236, 242, 250, 0.98);
const TXT_SECONDARY: D2D1_COLOR_F = col(196, 206, 224, 0.88);
const TXT_MUTED: D2D1_COLOR_F = col(146, 158, 180, 0.78);

pub struct LiquidUiState {
    pub active_tab: ActiveTab,
    pub mouse: Option<(f32, f32)>,
    pub mouse_down: bool,
    pub update_status: UpdateUiStatus,
    /// After a manual check, "Checking" stays up until this time even if the answer came sooner.
    pub update_checking_until: Option<Instant>,
    /// The current status came from a check the user asked for in Settings.
    pub update_user_checked: bool,
    dragging_slider: Option<DragSlider>,
    /// Controls tab scroll offset and its maximum (updated while drawing).
    controls_scroll: Cell<f32>,
    controls_max_scroll: Cell<f32>,
    /// Settings tab scroll offset (clamped while drawing).
    settings_scroll: Cell<f32>,
    /// Adaptive slider track and last value sent, while it is being dragged.
    adaptive_drag: Option<(RectF, u8)>,
    dragging_navbar: bool,
    last_hover_sig: u32,
    pub listening_keybind: Option<KeybindSlot>,

    // Time & Adaptive 0%-Idle-CPU Animation Gate
    start_instant: Instant,
    last_step: Instant,
    active_anim_until: Instant,
    confirm_disconnect_until: Option<Instant>,

    // Smooth Physics Springs
    pub tab_pill: Spring,
    pub anc_pill: Spring,
    pub bat_left: Spring,
    pub bat_case: Spring,
    pub bat_right: Spring,
    pub bento_ear: Spring,
    pub bento_popup: Spring,
    pub sw_startup: Spring,
    pub sw_autoroute: Spring,
    pub sw_single_pod: Spring,
    pub sw_stay_paused: Spring,
    pub sw_keep_on_top: Spring,
    pub sw_home_anim: Spring,
    /// Wheel movement over the tab bar that has not added up to a whole notch yet.
    tab_wheel: f32,
    pub sw_lowbat: Spring,
    pub sw_conv: Spring,
    pub sw_unmute_start: Spring,
    pub glass_style_pill: Spring,
    pub hover_cta: Spring,
    pub hover_bento_l: Spring,
    pub hover_bento_r: Spring,
    pub lid_open: Spring,
    pub left_dock: Spring,
    pub right_dock: Spring,
}

impl LiquidUiState {
    pub fn new(cfg: &AppConfig) -> Self {
        let now = Instant::now();
        Self {
            active_tab: ActiveTab::Overview,
            mouse: None,
            mouse_down: false,
            update_status: UpdateUiStatus::Idle,
            update_checking_until: None,
            update_user_checked: false,
            dragging_slider: None,
            controls_scroll: Cell::new(0.0),
            controls_max_scroll: Cell::new(0.0),
            settings_scroll: Cell::new(0.0),
            adaptive_drag: None,
            dragging_navbar: false,
            last_hover_sig: 0,
            listening_keybind: None,
            start_instant: now,
            last_step: now,
            active_anim_until: now + Duration::from_millis(600),
            confirm_disconnect_until: None,
            tab_pill: Spring::snappy(0.0),
            anc_pill: Spring::snappy(0.0),
            bat_left: Spring::new(0.0),
            bat_case: Spring::new(0.0),
            bat_right: Spring::new(0.0),
            bento_ear: Spring::bouncy(if cfg.auto_ear_detection { 1.0 } else { 0.0 }),
            bento_popup: Spring::bouncy(if cfg.show_case_popup { 1.0 } else { 0.0 }),
            sw_startup: Spring::bouncy(if cfg.run_on_startup { 1.0 } else { 0.0 }),
            sw_autoroute: Spring::bouncy(if cfg.auto_switch_audio_output {
                1.0
            } else {
                0.0
            }),
            sw_single_pod: Spring::bouncy(if cfg.single_airpod_mode { 1.0 } else { 0.0 }),
            sw_stay_paused: Spring::bouncy(if cfg.stay_paused_if_manual { 1.0 } else { 0.0 }),
            sw_keep_on_top: Spring::bouncy(if cfg.keep_on_top { 1.0 } else { 0.0 }),
            sw_home_anim: Spring::bouncy(if cfg.home_animations { 1.0 } else { 0.0 }),
            tab_wheel: 0.0,
            sw_lowbat: Spring::bouncy(if cfg.low_battery_notifications {
                1.0
            } else {
                0.0
            }),
            sw_conv: Spring::bouncy(0.0),
            sw_unmute_start: Spring::bouncy(if cfg.auto_unmute_on_start { 1.0 } else { 0.0 }),
            glass_style_pill: Spring::snappy(cfg.glass_style.as_index() as f32),
            hover_cta: Spring::new(0.0),
            hover_bento_l: Spring::new(0.0),
            hover_bento_r: Spring::new(0.0),
            lid_open: Spring::bouncy(0.0),
            left_dock: Spring::bouncy(0.0),
            right_dock: Spring::bouncy(0.0),
        }
    }

    /// Wakes the spring physics engine briefly (auto-disarms back to 0.00% CPU when settled).
    pub fn wake_animations(&mut self, duration_ms: u64) {
        let now = Instant::now();
        self.last_step = now;
        let target_until = now + Duration::from_millis(duration_ms.min(600));
        if target_until > self.active_anim_until {
            self.active_anim_until = target_until;
        }
    }

    pub fn on_window_shown(&mut self, state: &AirPodsState, cfg: &AppConfig) {
        self.update_user_checked = false;
        self.sync_targets(state, cfg);
        self.snap_all_springs();
        self.last_step = Instant::now();
    }

    fn snap_all_springs(&mut self) {
        for s in [
            &mut self.tab_pill,
            &mut self.anc_pill,
            &mut self.bat_left,
            &mut self.bat_case,
            &mut self.bat_right,
            &mut self.bento_ear,
            &mut self.bento_popup,
            &mut self.sw_startup,
            &mut self.sw_autoroute,
            &mut self.sw_single_pod,
            &mut self.sw_stay_paused,
            &mut self.sw_keep_on_top,
            &mut self.sw_home_anim,
            &mut self.sw_lowbat,
            &mut self.sw_conv,
            &mut self.sw_unmute_start,
            &mut self.glass_style_pill,
            &mut self.hover_cta,
            &mut self.hover_bento_l,
            &mut self.hover_bento_r,
            &mut self.lid_open,
            &mut self.left_dock,
            &mut self.right_dock,
        ] {
            s.pos = s.target;
            s.vel = 0.0;
        }
    }

    /// The tab to show: the active one, or AirPods if the active tab went away
    /// (for example Controls when the AAP bridge disconnects).
    fn shown_tab(&self, state: &AirPodsState) -> ActiveTab {
        if visible_tabs(state).contains(&self.active_tab) {
            self.active_tab
        } else {
            ActiveTab::Overview
        }
    }

    /// Window height (DIPs) that fits the shown tab, so short tabs don't leave empty space.
    pub fn window_height(&self, state: &AirPodsState) -> f32 {
        match self.shown_tab(state) {
            ActiveTab::Overview => MAIN_H,
            ActiveTab::Controls => controls::controls_window_height(state),
            ActiveTab::AudioOutput => MAIN_H,
            ActiveTab::Settings => MAIN_H,
        }
    }

    pub fn sync_targets(&mut self, state: &AirPodsState, cfg: &AppConfig) {
        self.active_tab = self.shown_tab(state);
        if self.listening_keybind == Some(KeybindSlot::CycleAnc) && !controls::anc_available(state)
        {
            self.listening_keybind = None;
        }
        let tab_idx = visible_tabs(state)
            .iter()
            .position(|t| *t == self.active_tab)
            .unwrap_or(0);
        self.tab_pill.set_target(tab_idx as f32);
        let mode_idx = match state.listening_mode {
            ListeningMode::NoiseCancellation => 0.0,
            ListeningMode::Adaptive => 1.0,
            ListeningMode::Transparency => 2.0,
            ListeningMode::Off => 3.0,
        };
        self.anc_pill.set_target(mode_idx);

        self.bat_left
            .set_target(state.left_battery.unwrap_or(0) as f32 / 100.0);
        self.bat_case
            .set_target(state.case_battery.unwrap_or(0) as f32 / 100.0);
        self.bat_right
            .set_target(state.right_battery.unwrap_or(0) as f32 / 100.0);

        self.bento_ear
            .set_target(if cfg.auto_ear_detection { 1.0 } else { 0.0 });
        self.bento_popup
            .set_target(if cfg.show_case_popup { 1.0 } else { 0.0 });
        self.sw_startup
            .set_target(if cfg.run_on_startup { 1.0 } else { 0.0 });
        self.sw_autoroute
            .set_target(if cfg.auto_switch_audio_output {
                1.0
            } else {
                0.0
            });
        self.sw_single_pod
            .set_target(if cfg.single_airpod_mode { 1.0 } else { 0.0 });
        self.sw_home_anim
            .set_target(if cfg.home_animations { 1.0 } else { 0.0 });
        self.sw_keep_on_top
            .set_target(if cfg.keep_on_top { 1.0 } else { 0.0 });
        self.sw_stay_paused
            .set_target(if cfg.stay_paused_if_manual { 1.0 } else { 0.0 });
        self.sw_lowbat.set_target(if cfg.low_battery_notifications {
            1.0
        } else {
            0.0
        });
        self.sw_conv.set_target(if state.conversation_awareness {
            1.0
        } else {
            0.0
        });
        self.sw_unmute_start
            .set_target(if cfg.auto_unmute_on_start { 1.0 } else { 0.0 });
        self.glass_style_pill
            .set_target(cfg.glass_style.as_index() as f32);

        // Physically accurate 3D case lid & AirPods docking targets:
        // - Lid opens smoothly ONLY when the physical case lid is open (`state.case_lid_open`).
        // - Each AirPod docks inside the case if it is charging OR disconnected/sealed inside the case.
        self.lid_open
            .set_target(if state.case_lid_open { 1.0 } else { 0.0 });
        self.left_dock
            .set_target(if state.left_in_case { 1.0 } else { 0.0 });
        self.right_dock
            .set_target(if state.right_in_case { 1.0 } else { 0.0 });
    }

    /// Advances smooth iOS spring physics; returns `false` once every spring settles (0.00% idle CPU!).
    pub fn step_physics(&mut self, state: &AirPodsState, cfg: &AppConfig) -> bool {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_step)
            .as_secs_f32()
            .clamp(0.001, 0.032);
        self.last_step = now;

        self.sync_targets(state, cfg);

        let cta_rect = Self::cta_rect();
        let bento_l = Self::bento_left_rect();
        let bento_r = Self::bento_right_rect();

        let is_ov = self.active_tab == ActiveTab::Overview;
        let cta_hovered = is_ov
            && self
                .mouse
                .map(|(mx, my)| cta_rect.contains(mx, my))
                .unwrap_or(false);
        let bl_hovered = is_ov
            && self
                .mouse
                .map(|(mx, my)| bento_l.contains(mx, my))
                .unwrap_or(false);
        let br_hovered = is_ov
            && self
                .mouse
                .map(|(mx, my)| bento_r.contains(mx, my))
                .unwrap_or(false);

        self.hover_cta
            .set_target(if cta_hovered { 1.0 } else { 0.0 });
        self.hover_bento_l
            .set_target(if bl_hovered { 1.0 } else { 0.0 });
        self.hover_bento_r
            .set_target(if br_hovered { 1.0 } else { 0.0 });

        if !cfg.home_animations {
            for s in [
                &mut self.bat_left,
                &mut self.bat_case,
                &mut self.bat_right,
                &mut self.lid_open,
                &mut self.left_dock,
                &mut self.right_dock,
            ] {
                s.snap(s.target);
            }
        }

        let mut moving = false;
        for s in [
            &mut self.tab_pill,
            &mut self.anc_pill,
            &mut self.bat_left,
            &mut self.bat_case,
            &mut self.bat_right,
            &mut self.bento_ear,
            &mut self.bento_popup,
            &mut self.sw_startup,
            &mut self.sw_autoroute,
            &mut self.sw_single_pod,
            &mut self.sw_stay_paused,
            &mut self.sw_keep_on_top,
            &mut self.sw_home_anim,
            &mut self.sw_lowbat,
            &mut self.sw_conv,
            &mut self.sw_unmute_start,
            &mut self.glass_style_pill,
            &mut self.hover_cta,
            &mut self.hover_bento_l,
            &mut self.hover_bento_r,
            &mut self.lid_open,
            &mut self.left_dock,
            &mut self.right_dock,
        ] {
            moving |= s.step(dt);
        }

        if let Some(until) = self.confirm_disconnect_until {
            if now >= until {
                self.confirm_disconnect_until = None;
            }
        }

        moving || self.dragging_slider.is_some() || self.confirm_disconnect_until.is_some()
    }

    pub fn phase_time(&self) -> f32 {
        if Instant::now() < self.active_anim_until {
            self.start_instant.elapsed().as_secs_f32()
        } else {
            // Smoothly freeze phase when parked so static frames never jitter
            PARKED_PHASE
        }
    }

    // ========================================================================
    // Pointer Input & Hit-Testing (DIP Coordinates)
    // ========================================================================

    /// Updates pointer coordinates; returns `true` ONLY if a slider is being dragged or the
    /// hovered interactive element actually changed — so moving over empty glass uses 0.00% CPU!
    pub fn on_mouse_move(
        &mut self,
        mx: f32,
        my: f32,
        state: &AirPodsState,
        cfg: &mut AppConfig,
        actions: &mut Vec<UiAction>,
    ) -> bool {
        self.mouse = Some((mx, my));

        if let Some(slider) = self.dragging_slider {
            match slider {
                DragSlider::AdaptiveLevel => self.drag_adaptive(mx, actions),
                slider => self.apply_slider_drag(slider, mx, cfg, actions),
            }
            self.wake_animations(200);
            return true;
        }

        // Smooth drag-between-tabs on the Liquid Glass navbar (just like `liquid-glass-navbar`!)
        if self.dragging_navbar {
            let seg_bar = NAVBAR;
            let inner = seg_bar.inset(3.0);
            let tabs = visible_tabs(state);
            let last = (tabs.len() - 1) as f32;
            let frac = ((mx - inner.x) / inner.w).clamp(0.0, 1.0) * last;
            self.tab_pill.pos = frac;
            self.tab_pill.target = frac;
            self.tab_pill.vel = 0.0;
            let next_tab = tabs[frac.round() as usize];
            self.active_tab = next_tab;
            self.wake_animations(200);
            return true;
        }

        let sig = self.compute_hover_sig(mx, my, state);
        if sig != self.last_hover_sig {
            self.last_hover_sig = sig;
            self.wake_animations(220);
            return true;
        }
        false
    }

    fn compute_hover_sig(&self, mx: f32, my: f32, state: &AirPodsState) -> u32 {
        let mut s: u32 = 0;
        if RectF::new(MAIN_W - 76.0, 16.0, 28.0, 28.0).contains(mx, my) {
            s |= 1 << 0;
        }
        if RectF::new(MAIN_W - 42.0, 16.0, 28.0, 28.0).contains(mx, my) {
            s |= 1 << 1;
        }
        let bar = NAVBAR;
        if bar.contains(mx, my) {
            let n = visible_tabs(state).len() as f32;
            let idx = (((mx - bar.x) / bar.w).clamp(0.0, 0.999) * n) as u32;
            s |= (idx + 1) << 2;
        }
        match self.active_tab {
            ActiveTab::Overview => {
                if Self::cta_rect().contains(mx, my) {
                    s |= 1 << 5;
                }
                if Self::bento_left_rect().contains(mx, my) {
                    s |= 1 << 6;
                }
                if Self::bento_right_rect().contains(mx, my) {
                    s |= 1 << 7;
                }
                if Self::overview_prev_rect().contains(mx, my) {
                    s |= 1 << 8;
                }
                if Self::overview_play_rect().contains(mx, my) {
                    s |= 1 << 9;
                }
                if Self::overview_next_rect().contains(mx, my) {
                    s |= 1 << 10;
                }
                if Self::overview_seek_rect().inset(-5.0).contains(mx, my) {
                    s |= 1 << 11;
                }
                if Self::overview_vol_refresh_rect().contains(mx, my) {
                    s |= 1 << 12;
                }
                if Self::overview_mute_rect().contains(mx, my) {
                    s |= 1 << 13;
                }
                if Self::overview_vol_rect().inset(-5.0).contains(mx, my) {
                    s |= 1 << 14;
                }
            }
            ActiveTab::Controls | ActiveTab::Settings => {
                // Rows are laid out dynamically; a coarse pointer grid is enough for hover.
                s |= ((my.max(0.0) / 6.0) as u32 & 0x7F) << 5;
                s |= ((mx.max(0.0) / 12.0) as u32 & 0x1F) << 12;
            }
            ActiveTab::AudioOutput => {
                if Self::audio_refresh_rect().contains(mx, my) {
                    s |= 1 << 5;
                }
                for i in 0..5 {
                    if RectF::new(24.0, 144.0 + (i as f32) * 56.0, MAIN_W - 48.0, 48.0)
                        .contains(mx, my)
                    {
                        s |= (i as u32 + 1) << 6;
                    }
                }
            }
        }
        s
    }

    pub fn on_mouse_leave(&mut self) {
        self.mouse = None;
        self.last_hover_sig = 0;
        self.dragging_slider = None;
        self.dragging_navbar = false;
        self.mouse_down = false;
        self.wake_animations(250);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_key_pressed(
        &mut self,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
        vk: u32,
        cfg: &mut AppConfig,
        actions: &mut Vec<UiAction>,
    ) -> bool {
        let Some(slot) = self.listening_keybind else {
            return false;
        };
        // Ignore standalone modifier keys while user holds them to compose a chord
        if matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
            return true;
        }
        // Escape cancels rebinding without changing the saved shortcut
        if vk == 0x1B {
            self.listening_keybind = None;
            return true;
        }
        // Backspace / Delete clears the shortcut
        let next = if vk == 0x08 || vk == 0x2E {
            Keybind {
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
                vk: 0,
            }
        } else {
            Keybind {
                ctrl,
                alt,
                shift,
                win,
                vk,
            }
        };
        match slot {
            KeybindSlot::ToggleUi => cfg.hotkey_toggle_ui = next,
            KeybindSlot::ConnectAudio => cfg.hotkey_connect_audio = next,
            KeybindSlot::CycleAnc => cfg.hotkey_cycle_anc = next,
        }
        self.listening_keybind = None;
        actions.push(UiAction::SaveConfig);
        true
    }

    pub fn on_mouse_up(&mut self) {
        self.mouse_down = false;
        self.dragging_slider = None;
        self.adaptive_drag = None;
        if self.dragging_navbar {
            self.dragging_navbar = false;
            self.wake_animations(220);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_left_down(
        &mut self,
        mx: f32,
        my: f32,
        state: &AirPodsState,
        cfg: &mut AppConfig,
        endpoints: &[AudioEndpointInfo],
        _serial_ports: &[String],
        actions: &mut Vec<UiAction>,
    ) {
        self.mouse = Some((mx, my));
        self.mouse_down = true;
        self.wake_animations(900);

        // 1. Header Circular Glass Buttons (`Preview Popup` & `Hide`) + Drag Area
        let btn_close = RectF::new(MAIN_W - 42.0, 16.0, 28.0, 28.0);
        let btn_sparkle = RectF::new(MAIN_W - 76.0, 16.0, 28.0, 28.0);
        if btn_close.contains(mx, my) {
            actions.push(UiAction::HideToTray);
            return;
        }
        if btn_sparkle.contains(mx, my) {
            actions.push(UiAction::TriggerTestPopup);
            return;
        }
        if my < 54.0 {
            actions.push(UiAction::StartWindowDrag);
            return;
        }

        // 2. Segmented Tab Control (`x: 14, y: 58, w: 340, h: 32`) — supports click & drag-to-scrub!
        let seg_bar = NAVBAR;
        if seg_bar.contains(mx, my) {
            self.dragging_navbar = true;
            let tabs = visible_tabs(state);
            let n = tabs.len();
            let idx = (((mx - seg_bar.x) / (seg_bar.w / n as f32)).floor() as usize).min(n - 1);
            self.select_tab(tabs[idx], idx, endpoints, actions);
            return;
        }

        // 3. Per-Tab Interactive Hit Testing
        match self.shown_tab(state) {
            ActiveTab::Overview => {
                // Connect / Disconnect Capsule with 2-step confirmation on Disconnect
                let cta = Self::cta_rect();
                if cta.contains(mx, my) {
                    if state.is_default_output {
                        let armed = self
                            .confirm_disconnect_until
                            .map(|u| Instant::now() < u)
                            .unwrap_or(false);
                        if armed {
                            self.confirm_disconnect_until = None;
                            actions.push(UiAction::ToggleConnectAudio);
                        } else {
                            self.confirm_disconnect_until =
                                Some(Instant::now() + Duration::from_secs(3));
                            self.wake_animations(3200);
                        }
                    } else {
                        self.confirm_disconnect_until = None;
                        actions.push(UiAction::ToggleConnectAudio);
                    }
                    return;
                }

                // Full Music Controls + Volume Card
                if Self::overview_prev_rect().contains(mx, my) {
                    actions.push(UiAction::MediaPrevTrack);
                    return;
                }
                if Self::overview_play_rect().contains(mx, my) {
                    actions.push(UiAction::ToggleMediaPlayPause);
                    return;
                }
                if Self::overview_next_rect().contains(mx, my) {
                    actions.push(UiAction::MediaNextTrack);
                    return;
                }
                if state.media_duration_secs > 1.0 && state.media_can_seek {
                    let seek_r = Self::overview_seek_rect();
                    if seek_r.inset(-6.0).contains(mx, my) {
                        self.dragging_slider = Some(DragSlider::MediaSeek);
                        self.apply_slider_drag(DragSlider::MediaSeek, mx, cfg, actions);
                        return;
                    }
                }
                if Self::overview_vol_refresh_rect().contains(mx, my) {
                    actions.push(UiAction::RefreshVolume);
                    return;
                }
                if state.connected_audio && Self::overview_mute_rect().contains(mx, my) {
                    actions.push(UiAction::ToggleAirPodsMute);
                    return;
                }
                let ov_vol = Self::overview_vol_rect();
                if state.connected_audio && ov_vol.inset(-6.0).contains(mx, my) {
                    self.dragging_slider = Some(DragSlider::OverviewVolume);
                    self.apply_slider_drag(DragSlider::OverviewVolume, mx, cfg, actions);
                    return;
                }

                // Bento Tile 1: Ear Detection
                let bento_l = Self::bento_left_rect();
                if bento_l.contains(mx, my) {
                    cfg.auto_ear_detection = !cfg.auto_ear_detection;
                    actions.push(UiAction::SaveConfig);
                    return;
                }

                // Bento Tile 2: Case Proximity Sheet
                let bento_r = Self::bento_right_rect();
                if bento_r.contains(mx, my) {
                    cfg.show_case_popup = !cfg.show_case_popup;
                    actions.push(UiAction::SaveConfig);
                }
            }
            ActiveTab::Controls => {
                self.controls_on_left_down(mx, my, state, actions);
            }
            ActiveTab::AudioOutput => {
                if Self::audio_refresh_rect().contains(mx, my) {
                    actions.push(UiAction::RefreshAudioEndpoints);
                    return;
                }

                for (i, ep) in endpoints.iter().take(5).enumerate() {
                    let row = RectF::new(24.0, 144.0 + (i as f32) * 56.0, MAIN_W - 48.0, 48.0);
                    if row.contains(mx, my) && !ep.is_default {
                        actions.push(UiAction::SelectAudioEndpoint(ep.id.clone()));
                        return;
                    }
                }
            }
            ActiveTab::Settings => {
                self.settings_on_left_down(mx, my, state, cfg, actions);
            }
        }
    }

    fn select_tab(
        &mut self,
        tab: ActiveTab,
        index: usize,
        endpoints: &[AudioEndpointInfo],
        actions: &mut Vec<UiAction>,
    ) {
        if self.active_tab == tab {
            return;
        }
        self.active_tab = tab;
        self.tab_pill.set_target(index as f32);
        // Only stall-refresh endpoints if none are loaded yet; avoids click hitch!
        if tab == ActiveTab::AudioOutput && endpoints.is_empty() {
            actions.push(UiAction::RefreshAudioEndpoints);
        }
    }

    /// Scrolling over the tab bar moves one tab per notch: down for the next, up for the previous.
    fn scroll_navbar(
        &mut self,
        notches: f32,
        state: &AirPodsState,
        endpoints: &[AudioEndpointInfo],
        actions: &mut Vec<UiAction>,
    ) {
        if self.tab_wheel * notches < 0.0 {
            self.tab_wheel = 0.0;
        }
        self.tab_wheel += notches;
        let steps = (self.tab_wheel + self.tab_wheel.signum() * 0.001).trunc();
        if steps == 0.0 {
            return;
        }
        self.tab_wheel -= steps;
        let tabs = visible_tabs(state);
        let shown = self.shown_tab(state);
        let current = tabs.iter().position(|t| *t == shown).unwrap_or(0) as i32;
        let next = (current - steps as i32).clamp(0, tabs.len() as i32 - 1) as usize;
        self.wake_animations(900);
        self.select_tab(tabs[next], next, endpoints, actions);
    }

    pub fn on_mouse_wheel(
        &mut self,
        mx: f32,
        my: f32,
        delta_notches: f32,
        state: &AirPodsState,
        endpoints: &[AudioEndpointInfo],
        actions: &mut Vec<UiAction>,
    ) {
        self.mouse = Some((mx, my));
        if delta_notches.abs() < 0.01 {
            return;
        }
        if NAVBAR.contains(mx, my) {
            self.scroll_navbar(delta_notches, state, endpoints, actions);
            return;
        }
        let steps = if delta_notches > 0.0 {
            1.0_f32
        } else {
            -1.0_f32
        };

        match self.active_tab {
            ActiveTab::Controls => self.scroll_controls(delta_notches),
            ActiveTab::Overview => {
                let seek_r = Self::overview_seek_rect();
                if state.media_duration_secs > 1.0
                    && state.media_can_seek
                    && seek_r.inset(-8.0).contains(mx, my)
                {
                    let step_frac = 5.0 / state.media_duration_secs.max(1.0);
                    let cur_frac =
                        (state.media_position_secs / state.media_duration_secs).clamp(0.0, 1.0);
                    let next = (cur_frac + steps * step_frac).clamp(0.0, 1.0);
                    actions.push(UiAction::SeekMediaFraction(next));
                    self.wake_animations(250);
                } else {
                    let vol_zone = RectF::new(14.0, 466.0, MAIN_W - 28.0, 62.0);
                    if state.connected_audio
                        && (vol_zone.contains(mx, my)
                            || Self::overview_vol_rect().inset(-12.0).contains(mx, my))
                    {
                        let next = (state.airpods_volume + steps * 0.04).clamp(0.0, 1.0);
                        actions.push(UiAction::SetAirPodsVolume(next));
                        self.wake_animations(300);
                    }
                }
            }
            ActiveTab::Settings => self.scroll_settings(delta_notches, state),
            ActiveTab::AudioOutput => {}
        }
    }

    fn cta_rect() -> RectF {
        RectF::new(26.0, 265.0, MAIN_W - 52.0, 34.0)
    }

    fn bento_left_rect() -> RectF {
        RectF::new(14.0, 318.0, 166.0, 78.0)
    }

    fn bento_right_rect() -> RectF {
        RectF::new(188.0, 318.0, 166.0, 78.0)
    }

    fn overview_prev_rect() -> RectF {
        RectF::new(MAIN_W - 122.0, 414.0, 28.0, 28.0)
    }

    fn overview_play_rect() -> RectF {
        RectF::new(MAIN_W - 88.0, 414.0, 28.0, 28.0)
    }

    fn overview_next_rect() -> RectF {
        RectF::new(MAIN_W - 54.0, 414.0, 28.0, 28.0)
    }

    fn overview_seek_rect() -> RectF {
        RectF::new(62.0, 451.0, MAIN_W - 124.0, 8.0)
    }

    fn overview_vol_refresh_rect() -> RectF {
        RectF::new(MAIN_W - 122.0, 472.0, 24.0, 24.0)
    }

    fn overview_mute_rect() -> RectF {
        RectF::new(MAIN_W - 92.0, 472.0, 66.0, 24.0)
    }

    fn overview_vol_rect() -> RectF {
        RectF::new(26.0, 499.0, MAIN_W - 52.0, 18.0)
    }

    fn audio_refresh_rect() -> RectF {
        RectF::new(MAIN_W - 96.0, 108.0, 70.0, 24.0)
    }

    /// The update status as the card shows it: "Checking" while a manual check is held.
    fn shown_update_status(&self) -> &UpdateUiStatus {
        match self.update_checking_until {
            Some(until) if Instant::now() < until => &UpdateUiStatus::Checking,
            _ => &self.update_status,
        }
    }

    fn apply_slider_drag(
        &self,
        slider: DragSlider,
        mx: f32,
        cfg: &mut AppConfig,
        actions: &mut Vec<UiAction>,
    ) {
        match slider {
            DragSlider::LowBattery => {
                let r = Self::settings_track();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                let val = (5.0 + t * 35.0).round() as u8;
                if cfg.low_battery_threshold != val {
                    cfg.low_battery_threshold = val;
                    actions.push(UiAction::SaveConfig);
                }
            }
            DragSlider::MinRssi => {
                let r = Self::settings_track();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                let val = (-95.0 + t * 50.0).round() as i16;
                if cfg.min_rssi_dbm != val {
                    cfg.min_rssi_dbm = val;
                    actions.push(UiAction::SaveConfig);
                }
            }
            DragSlider::OverviewVolume => {
                let r = Self::overview_vol_rect();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                actions.push(UiAction::SetAirPodsVolume(t));
            }
            // Handled by `drag_adaptive`, which also needs `&mut self`.
            DragSlider::AdaptiveLevel => {}
            DragSlider::MediaSeek => {
                let r = Self::overview_seek_rect();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                actions.push(UiAction::SeekMediaFraction(t));
            }
            DragSlider::RemoveToPauseDelay => {
                let r = Self::settings_track();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                // Snap to 100ms increments (0.0s .. 3.0s)
                let val = ((t * 30.0).round() as u32) * 100;
                if cfg.remove_to_pause_delay_ms != val {
                    cfg.remove_to_pause_delay_ms = val;
                    actions.push(UiAction::SaveConfig);
                }
            }
            DragSlider::GlassTransparency => {
                let r = Self::settings_track();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                let snapped = (t * 100.0).round() / 100.0;
                if (cfg.glass_transparency - snapped).abs() > 0.005 {
                    cfg.glass_transparency = snapped;
                    actions.push(UiAction::SaveConfig);
                }
            }
            DragSlider::GlassBlur => {
                let r = Self::settings_track();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                let snapped = (t * 100.0).round() / 100.0;
                if (cfg.glass_blur - snapped).abs() > 0.005 {
                    cfg.glass_blur = snapped;
                    actions.push(UiAction::SaveConfig);
                }
            }
            DragSlider::GlassDistortion => {
                let r = Self::settings_track();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                let snapped = (t * 100.0).round() / 100.0;
                if (cfg.glass_distortion - snapped).abs() > 0.005 {
                    cfg.glass_distortion = snapped;
                    actions.push(UiAction::SaveConfig);
                }
            }
        }
    }

    // ========================================================================
    // Master Direct2D Render Pass (Main Liquid Glass Popover)
    // ========================================================================

    pub fn render_main_window(
        &self,
        p: &D2DPainter,
        state: &AirPodsState,
        cfg: &AppConfig,
        endpoints: &[AudioEndpointInfo],
        has_gpu_backdrop: bool,
    ) {
        if !has_gpu_backdrop {
            p.clear_transparent();
        }

        // The window is sized to this same height before painting (see `window_height`).
        let shell = RectF::new(0.0, 0.0, MAIN_W, self.window_height(state));
        let still = !cfg.home_animations && self.shown_tab(state) == ActiveTab::Overview;
        let phase = if still {
            PARKED_PHASE
        } else {
            self.phase_time()
        };

        // 1. Ultra-Transparent Neutral Smoky Glass Shell (lets live DWM Acrylic shine vividly through!)
        // Matches `soheab-com/liquid-glass-navbar` clear/dark glass surface + `DWMWCP_ROUND` 8px corners.
        let th = crate::glass_theme::current();
        let shell_radius = if th.is_acrylic { 8.0 } else { 24.0 };
        let shell_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: col(255, 255, 255, th.shell_top_alpha),
            },
            D2D1_GRADIENT_STOP {
                position: 0.42,
                color: col(117, 118, 122, th.shell_mid_alpha),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: col(18, 20, 28, th.shell_bot_alpha),
            },
        ];
        p.fill_linear_round(
            shell,
            shell_radius,
            pt(0.0, 0.0),
            pt(MAIN_W * 0.55, MAIN_H),
            &shell_stops,
        );
        if th.is_acrylic {
            p.fill_acrylic_grain(shell, 8.0, th.acrylic_grain_alpha);
        }

        let orb_x1 = MAIN_W * (0.26 + 0.06 * (phase * 0.7).sin());
        let orb_x2 = MAIN_W * (0.76 - 0.06 * (phase * 0.6).cos());
        p.fill_radial_glow(
            orb_x1,
            95.0,
            135.0,
            105.0,
            if state.connected_audio {
                col(10, 132, 255, 0.08)
            } else {
                col(143, 193, 255, 0.06)
            },
        );
        p.fill_radial_glow(
            orb_x2,
            150.0,
            115.0,
            95.0,
            if state.connected_audio {
                col(48, 209, 88, 0.065)
            } else {
                col(100, 210, 255, 0.055)
            },
        );

        // Top iOS Grabber Handle Pill
        p.fill_solid_round(
            RectF::new(MAIN_W * 0.5 - 17.0, 5.0, 34.0, 3.2),
            1.6,
            col(255, 255, 255, 0.28),
        );

        // 2. Draggable Header Bar
        self.render_header(p, state);

        // 3. Sliding Liquid Glass Segmented Tab Pill
        self.render_segmented_tabs(p, state);

        // 4. Active View Content
        match self.shown_tab(state) {
            ActiveTab::Overview => self.render_overview_tab(p, state, phase),
            ActiveTab::Controls => self.render_controls_tab(p, state),
            ActiveTab::AudioOutput => self.render_audio_tab(p, state, endpoints, phase),
            ActiveTab::Settings => self.render_settings_tab(p, state, cfg),
        }

        if th.is_acrylic {
            // Native Windows 11 Fluent Acrylic outer stroke (8px matching DWMWCP_ROUND)
            p.stroke_solid_round(shell.inset(0.5), 7.5, col(255, 255, 255, 0.11), 1.0);
        } else {
            // Super-rounded OLED/iPhone outer hairline + dual-edge chromatic refraction + specular bevel (`24px`)
            p.stroke_solid_round(
                shell.inset(0.4),
                23.6,
                col(0, 0, 0, th.shell_hairline_alpha.max(0.48)),
                0.9,
            );
            // Inner curved cyan -> clear -> magenta optical refraction edge
            let shell_chroma = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: col(60, 200, 255, 0.28 * th.card_edge_chroma),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.28,
                    color: col(255, 255, 255, 0.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.72,
                    color: col(255, 255, 255, 0.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: col(255, 90, 180, 0.24 * th.card_edge_chroma),
                },
            ];
            p.stroke_linear_round(
                shell.inset(2.1),
                21.9,
                1.4,
                pt(0.0, 0.0),
                pt(MAIN_W, MAIN_H),
                &shell_chroma,
            );
            let frame_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: col(255, 255, 255, th.shell_rim_top_alpha),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.30,
                    color: col(200, 226, 255, th.shell_rim_mid_alpha),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.70,
                    color: col(165, 215, 255, th.shell_rim_mid_alpha * 0.75),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: col(255, 255, 255, th.shell_rim_bot_alpha),
                },
            ];
            p.stroke_linear_round(
                shell.inset(1.0),
                23.0,
                1.1,
                pt(0.0, 0.0),
                pt(MAIN_W, MAIN_H),
                &frame_stops,
            );
            // Subtle top-edge specular highlight arc along the outer OLED glass rim
            p.line(
                28.0,
                1.2,
                MAIN_W - 28.0,
                1.2,
                col(255, 255, 255, th.shell_specular_alpha),
                1.0,
            );
            // Soft bottom bounce highlight arc
            p.line(
                32.0,
                MAIN_H - 1.2,
                MAIN_W - 32.0,
                MAIN_H - 1.2,
                col(255, 255, 255, th.shell_specular_alpha * 0.42),
                0.9,
            );
        }
    }

    fn render_header(&self, p: &D2DPainter, state: &AirPodsState) {
        // Pulsing status jewel
        let dot_x = 22.0;
        let dot_y = 25.0;
        let dot_col = if state.connected_audio {
            IOS_GREEN
        } else if state.last_updated.is_some() {
            IOS_CYAN
        } else {
            TXT_MUTED
        };
        if state.connected_audio {
            p.fill_radial_glow(dot_x, dot_y, 9.0, 9.0, col(48, 209, 88, 0.42));
        }
        p.fill_circle(dot_x, dot_y, 3.8, dot_col);

        // Crisp Display Title + Subtitle
        p.text(
            &state.device_name,
            RectF::new(33.0, 12.0, MAIN_W - 118.0, 24.0),
            TextStyle::DisplayTitle,
            TXT_PRIMARY,
            AlignH::Left,
            true,
        );

        let status_label = if state.connected_audio {
            format!(
                "{}  •  CONNECTED",
                state.model.display_name().to_uppercase()
            )
        } else if state.last_updated.is_some() {
            format!("{}  •  NEARBY", state.model.display_name().to_uppercase())
        } else {
            format!("{}  •  STANDBY", state.model.display_name().to_uppercase())
        };
        p.text(
            &status_label,
            RectF::new(33.0, 34.0, MAIN_W - 118.0, 15.0),
            TextStyle::MicroCaps,
            TXT_SECONDARY,
            AlignH::Left,
            true,
        );

        // Circular Liquid Glass Icon Buttons (Sparkle Preview + Hide)
        let btn_sparkle = RectF::new(MAIN_W - 76.0, 16.0, 28.0, 28.0);
        let hov_sp = self
            .mouse
            .map(|(x, y)| btn_sparkle.contains(x, y))
            .unwrap_or(false);
        p.draw_glass_button(btn_sparkle, 14.0, hov_sp);
        p.icon_sparkle(
            btn_sparkle.cx(),
            btn_sparkle.cy(),
            6.2,
            if hov_sp { IOS_CYAN } else { TXT_PRIMARY },
        );

        let btn_close = RectF::new(MAIN_W - 42.0, 16.0, 28.0, 28.0);
        let hov_cl = self
            .mouse
            .map(|(x, y)| btn_close.contains(x, y))
            .unwrap_or(false);
        p.draw_glass_button(btn_close, 14.0, hov_cl);
        p.icon_close(
            btn_close.cx(),
            btn_close.cy(),
            5.8,
            if hov_cl { TXT_PRIMARY } else { TXT_SECONDARY },
        );
    }

    fn render_segmented_tabs(&self, p: &D2DPainter, state: &AirPodsState) {
        let tabs = visible_tabs(state);
        let n = tabs.len() as f32;
        let bar = NAVBAR;
        let th = crate::glass_theme::current();
        // Glass bar track with neutral dark hairline + subtle rim (like `.lg-navbar`)
        p.fill_solid_round(bar, 16.0, col(117, 118, 122, th.bar_fill_alpha));
        p.stroke_solid_round(
            RectF::new(bar.x - 0.3, bar.y - 0.3, bar.w + 0.6, bar.h + 0.6),
            16.3,
            col(0, 0, 0, th.bar_hairline_alpha),
            0.7,
        );
        p.stroke_solid_round(bar, 16.0, col(255, 255, 255, th.bar_rim_alpha), 0.95);

        let inner = bar.inset(3.0);
        let seg_w = inner.w / n;
        let thumb_x = inner.x + self.tab_pill.pos.clamp(-0.1, n - 0.9) * seg_w;
        let thumb = RectF::new(thumb_x, inner.y, seg_w, inner.h);
        let vel_chroma = (self.tab_pill.vel.abs() * 0.28).clamp(0.0, 1.0);
        let bar_hov = self.mouse.map(|(x, y)| bar.contains(x, y)).unwrap_or(false);
        let chroma = vel_chroma.max(if bar_hov { 0.38 } else { 0.14 });
        p.draw_liquid_lens(thumb, 13.0, chroma, None);

        for (i, tab) in tabs.iter().enumerate() {
            let cell = RectF::new(inner.x + (i as f32) * seg_w, inner.y, seg_w, inner.h);
            let active = self.active_tab == *tab;
            let hovered = self
                .mouse
                .map(|(x, y)| cell.contains(x, y))
                .unwrap_or(false);
            p.text(
                tab.label(),
                cell,
                if active {
                    TextStyle::BodySemibold
                } else {
                    TextStyle::BodyRegular
                },
                if active || hovered {
                    TXT_PRIMARY
                } else {
                    TXT_SECONDARY
                },
                AlignH::Center,
                false,
            );
        }
    }

    fn render_overview_tab(&self, p: &D2DPainter, state: &AirPodsState, phase: f32) {
        // 1. Studio Hero Card
        let hero = RectF::new(14.0, 98.0, MAIN_W - 28.0, 212.0);
        p.draw_liquid_card(hero, 20.0, self.mouse, 0.0, None);

        let stage = RectF::new(hero.x + 6.0, hero.y + 4.0, hero.w - 12.0, 90.0);
        p.draw_spatial_silk_waves(
            stage,
            state.listening_mode,
            state.connected_audio,
            phase * 1.8,
        );
        let bob = (phase * 2.1).sin() * 2.2;
        p.draw_studio_airpods_stage(
            stage,
            state.model,
            bob,
            state.case_charging,
            self.lid_open.pos,
            self.left_dock.pos,
            self.right_dock.pos,
        );

        // 3 Radial Gradient Battery Gauges (`Left`, `Case`, `Right`)
        let col_w = (hero.w - 20.0) / 3.0;
        self.render_radial_battery(
            p,
            RectF::new(hero.x + 10.0, hero.y + 96.0, col_w, 64.0),
            "Left",
            state.left_battery,
            self.bat_left.pos,
            state.left_charging,
            state.left_in_ear,
            state.left_in_case,
        );
        self.render_radial_battery(
            p,
            RectF::new(hero.x + 10.0 + col_w, hero.y + 96.0, col_w, 64.0),
            "Case",
            state.case_battery,
            self.bat_case.pos,
            state.case_charging,
            false,
            false,
        );
        self.render_radial_battery(
            p,
            RectF::new(hero.x + 10.0 + col_w * 2.0, hero.y + 96.0, col_w, 64.0),
            "Right",
            state.right_battery,
            self.bat_right.pos,
            state.right_charging,
            state.right_in_ear,
            state.right_in_case,
        );

        // Primary Liquid Glass Action Capsule
        let cta = Self::cta_rect();
        let hov = self.hover_cta.pos.clamp(0.0, 1.0);
        let confirming_disconnect = state.is_default_output
            && self
                .confirm_disconnect_until
                .map(|u| Instant::now() < u)
                .unwrap_or(false);

        let cta_stops = if confirming_disconnect {
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: lerp_col(col(235, 68, 58, 0.90), col(255, 92, 82, 0.98), hov),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: lerp_col(col(196, 46, 46, 0.94), col(224, 62, 62, 0.98), hov),
                },
            ]
        } else if state.is_default_output {
            // Restrained frosted coral-tinted glass so users don't mistake Disconnect for a primary green CTA
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: lerp_col(col(255, 92, 84, 0.18), col(255, 92, 84, 0.30), hov),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: lerp_col(col(165, 44, 42, 0.22), col(204, 52, 48, 0.34), hov),
                },
            ]
        } else {
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: lerp_col(col(18, 142, 255, 0.90), col(68, 172, 255, 0.98), hov),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: lerp_col(col(10, 108, 235, 0.94), col(36, 132, 255, 0.98), hov),
                },
            ]
        };
        p.fill_linear_round(
            cta,
            17.0,
            pt(cta.x, cta.y),
            pt(cta.right(), cta.bottom()),
            &cta_stops,
        );
        let cta_border = if confirming_disconnect {
            col(255, 130, 120, 0.80)
        } else if state.is_default_output {
            col(255, 105, 97, 0.42 + hov * 0.22)
        } else {
            col(255, 255, 255, 0.42 + hov * 0.2)
        };
        p.line(
            cta.x + 16.0,
            cta.y + 1.0,
            cta.right() - 16.0,
            cta.y + 1.0,
            col(
                255,
                255,
                255,
                if state.is_default_output && !confirming_disconnect {
                    0.20 + hov * 0.10
                } else {
                    0.36 + hov * 0.16
                },
            ),
            0.9,
        );
        p.stroke_solid_round(cta, 17.0, cta_border, 1.0);

        if confirming_disconnect {
            p.text(
                "Click Again to Disconnect",
                cta,
                TextStyle::BodySemibold,
                TXT_PRIMARY,
                AlignH::Center,
                false,
            );
        } else if state.is_default_output {
            let disc_fg = lerp_col(col(255, 176, 170, 0.96), col(255, 224, 220, 1.0), hov);
            p.icon_equalizer(cta.x + 74.0, cta.cy(), 13.0, disc_fg, phase, true);
            p.text(
                "Disconnect AirPods",
                RectF::new(cta.x + 18.0, cta.y, cta.w - 18.0, cta.h),
                TextStyle::BodySemibold,
                disc_fg,
                AlignH::Center,
                false,
            );
        } else {
            p.icon_airpods(cta.x + 84.0, cta.cy(), 13.5, TXT_PRIMARY);
            p.text(
                "Connect AirPods",
                RectF::new(cta.x + 18.0, cta.y, cta.w - 18.0, cta.h),
                TextStyle::BodySemibold,
                TXT_PRIMARY,
                AlignH::Center,
                false,
            );
        }

        // 2. 2-Column Control Center Bento Tiles (`Ear Detection` & `Case Popup`)
        self.render_bento_tile(
            p,
            Self::bento_left_rect(),
            "Ear Detection",
            if self.bento_ear.target > 0.5 {
                "Auto-pause media"
            } else {
                "Auto-pause off"
            },
            self.bento_ear.pos,
            self.hover_bento_l.pos,
            IOS_GREEN,
            true,
        );

        self.render_bento_tile(
            p,
            Self::bento_right_rect(),
            "Case Popup",
            if self.bento_popup.target > 0.5 {
                "Show on lid open"
            } else {
                "Popup disabled"
            },
            self.bento_popup.pos,
            self.hover_bento_r.pos,
            IOS_BLUE,
            false,
        );

        // 3. Full Music Control & Volume Card (only on Overview — no duplicate on Audio tab!)
        self.render_now_playing_and_volume_card(
            p,
            state,
            RectF::new(14.0, 404.0, MAIN_W - 28.0, 122.0),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_bento_tile(
        &self,
        p: &D2DPainter,
        r: RectF,
        title: &str,
        sub: &str,
        anim_on: f32,
        hover_t: f32,
        accent: D2D1_COLOR_F,
        is_ear_icon: bool,
    ) {
        let on_t = anim_on.clamp(0.0, 1.0);
        let hov = hover_t.clamp(0.0, 1.0);

        let tint = if on_t > 0.05 {
            Some(D2D1_COLOR_F {
                a: 0.16 * on_t,
                ..accent
            })
        } else {
            None
        };
        p.draw_liquid_card(r, 18.0, self.mouse, hov, tint);

        // Top row: icon badge, lit in the accent colour while on
        let ic_cx = r.x + 26.0;
        let ic_cy = r.y + 24.0;
        let badge_col = lerp_col(col(255, 255, 255, 0.10 + hov * 0.06), accent, on_t);
        if on_t > 0.2 {
            p.fill_radial_glow(
                ic_cx,
                ic_cy,
                20.0,
                20.0,
                D2D1_COLOR_F {
                    a: 0.30 * on_t,
                    ..accent
                },
            );
        }
        p.fill_circle(ic_cx, ic_cy, 13.5, badge_col);
        p.stroke_circle(
            ic_cx,
            ic_cy,
            13.5,
            col(255, 255, 255, 0.28 + hov * 0.14),
            0.9,
        );

        let glyph_col = if on_t > 0.4 {
            TXT_PRIMARY
        } else {
            TXT_SECONDARY
        };
        if is_ear_icon {
            p.icon_ear(ic_cx, ic_cy, 8.2, glyph_col);
        } else {
            p.icon_sparkle(ic_cx, ic_cy, 6.8, glyph_col);
        }

        // Bottom row: Clear title + plain-English description
        let title_y = r.bottom() - 37.0;
        p.text(
            title,
            RectF::new(r.x + 13.0, title_y, r.w - 26.0, 17.0),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            true,
        );
        p.text(
            sub,
            RectF::new(r.x + 13.0, title_y + 16.5, r.w - 26.0, 15.0),
            TextStyle::CaptionMuted,
            if on_t > 0.5 { TXT_SECONDARY } else { TXT_MUTED },
            AlignH::Left,
            true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_radial_battery(
        &self,
        p: &D2DPainter,
        r: RectF,
        label: &str,
        pct: Option<u8>,
        anim_frac: f32,
        charging: bool,
        in_ear: bool,
        in_case: bool,
    ) {
        let cx = r.cx();
        let cy = r.y + 23.0;
        let rad = 19.5;

        // Subtle ambient glow for charging or low battery
        if let Some(val) = pct {
            if charging {
                p.fill_radial_glow(cx, cy, 26.0, 26.0, col(48, 209, 88, 0.14));
            } else if val <= 20 {
                p.fill_radial_glow(cx, cy, 26.0, 26.0, col(255, 69, 58, 0.16));
            }
        }

        // Frosted ring track
        p.stroke_circle(cx, cy, rad, col(255, 255, 255, 0.12), 3.8);

        if let Some(val) = pct {
            let (c0, c1) = if charging {
                (IOS_GREEN, IOS_MINT)
            } else if val <= 20 {
                (IOS_CORAL, IOS_ORANGE)
            } else if val <= 35 {
                (IOS_AMBER, IOS_ORANGE)
            } else {
                (IOS_GREEN, IOS_CYAN)
            };

            let frac = anim_frac.clamp(0.0, 1.0);
            if val > 0 || frac > 0.01 {
                p.draw_gradient_arc(cx, cy, rad, frac.max(0.03), 3.8, c0, c1);
            }
            p.text(
                &format!("{val}%"),
                RectF::new(cx - 22.0, cy - 10.0, 44.0, 20.0),
                TextStyle::RingPercent,
                TXT_PRIMARY,
                AlignH::Center,
                false,
            );
        } else {
            p.text(
                "—",
                RectF::new(cx - 16.0, cy - 10.0, 32.0, 20.0),
                TextStyle::RingPercent,
                TXT_MUTED,
                AlignH::Center,
                false,
            );
        }

        // Label + Vector Bolt / In-Ear / In-Case status
        let cap_y = r.y + 47.0;
        if charging {
            p.text(
                label,
                RectF::new(r.x, cap_y, r.w - 10.0, 15.0),
                TextStyle::CaptionMedium,
                TXT_SECONDARY,
                AlignH::Center,
                false,
            );
            p.icon_bolt(cx + 19.0, cap_y + 7.5, 9.5, IOS_GREEN);
        } else if in_ear {
            p.text(
                &format!("{label} • In Ear"),
                RectF::new(r.x, cap_y, r.w, 15.0),
                TextStyle::CaptionMedium,
                IOS_CYAN,
                AlignH::Center,
                false,
            );
        } else if in_case && pct.is_some() && label != "Case" {
            p.text(
                &format!("{label} • Case"),
                RectF::new(r.x, cap_y, r.w, 15.0),
                TextStyle::CaptionMedium,
                TXT_SECONDARY,
                AlignH::Center,
                false,
            );
        } else if pct.is_some() && label != "Case" {
            p.text(
                &format!("{label} • Out"),
                RectF::new(r.x, cap_y, r.w, 15.0),
                TextStyle::CaptionMedium,
                IOS_AMBER,
                AlignH::Center,
                false,
            );
        } else {
            p.text(
                label,
                RectF::new(r.x, cap_y, r.w, 15.0),
                TextStyle::CaptionMedium,
                TXT_SECONDARY,
                AlignH::Center,
                false,
            );
        }
    }

    /// Full Liquid Glass Now Playing (Title/Artist, Prev/Play/Next, Seek Bar) + Volume Card.
    fn render_now_playing_and_volume_card(
        &self,
        p: &D2DPainter,
        state: &AirPodsState,
        card: RectF,
    ) {
        p.draw_liquid_card(card, 18.0, self.mouse, 0.0, None);

        // --- Row 1: Now Playing Metadata + Transport Buttons ---
        let title_txt = if state.media_title.is_empty() {
            if state.media_playing {
                "Now Playing"
            } else {
                "No Media Playing"
            }
        } else {
            &state.media_title
        };
        let artist_txt = if !state.media_artist.is_empty() {
            state.media_artist.as_str()
        } else if state.media_playing {
            "Active Audio Session"
        } else {
            "Start playback to control"
        };

        p.text(
            title_txt,
            RectF::new(card.x + 14.0, card.y + 8.0, card.w - 134.0, 18.0),
            TextStyle::BodySemibold,
            if state.media_title.is_empty() && !state.media_playing {
                TXT_SECONDARY
            } else {
                TXT_PRIMARY
            },
            AlignH::Left,
            true,
        );
        p.text(
            artist_txt,
            RectF::new(card.x + 14.0, card.y + 25.0, card.w - 134.0, 15.0),
            TextStyle::CaptionMuted,
            TXT_MUTED,
            AlignH::Left,
            true,
        );

        // Prev Track Button
        let btn_prev = Self::overview_prev_rect();
        let prev_hov = self
            .mouse
            .map(|(x, y)| btn_prev.contains(x, y))
            .unwrap_or(false);
        p.fill_solid_round(
            btn_prev,
            14.0,
            col(255, 255, 255, if prev_hov { 0.20 } else { 0.08 }),
        );
        p.stroke_solid_round(
            btn_prev,
            14.0,
            col(255, 255, 255, if prev_hov { 0.36 } else { 0.18 }),
            0.9,
        );
        p.icon_prev_track(
            btn_prev.cx(),
            btn_prev.cy(),
            5.4,
            if prev_hov { TXT_PRIMARY } else { TXT_SECONDARY },
        );

        // Play / Pause Button
        let btn_play = Self::overview_play_rect();
        let play_hov = self
            .mouse
            .map(|(x, y)| btn_play.contains(x, y))
            .unwrap_or(false);
        p.fill_solid_round(
            btn_play,
            14.0,
            if state.media_playing {
                col(48, 209, 88, if play_hov { 0.36 } else { 0.24 })
            } else {
                col(255, 255, 255, if play_hov { 0.22 } else { 0.11 })
            },
        );
        p.stroke_solid_round(
            btn_play,
            14.0,
            if state.media_playing {
                IOS_GREEN
            } else {
                col(255, 255, 255, if play_hov { 0.42 } else { 0.24 })
            },
            0.95,
        );
        let play_col = if state.media_playing {
            IOS_GREEN
        } else {
            TXT_PRIMARY
        };
        if state.media_playing {
            p.icon_pause(btn_play.cx(), btn_play.cy(), 5.0, play_col);
        } else {
            p.icon_play(btn_play.cx() + 0.6, btn_play.cy(), 5.2, play_col);
        }

        // Next Track Button
        let btn_next = Self::overview_next_rect();
        let next_hov = self
            .mouse
            .map(|(x, y)| btn_next.contains(x, y))
            .unwrap_or(false);
        p.fill_solid_round(
            btn_next,
            14.0,
            col(255, 255, 255, if next_hov { 0.20 } else { 0.08 }),
        );
        p.stroke_solid_round(
            btn_next,
            14.0,
            col(255, 255, 255, if next_hov { 0.36 } else { 0.18 }),
            0.9,
        );
        p.icon_next_track(
            btn_next.cx(),
            btn_next.cy(),
            5.4,
            if next_hov { TXT_PRIMARY } else { TXT_SECONDARY },
        );

        // --- Row 2: Interactive Track Progress / Seek Bar ---
        let seek_r = Self::overview_seek_rect();
        let has_dur = state.media_duration_secs > 1.0;
        let seek_frac = if has_dur {
            (state.media_position_secs / state.media_duration_secs).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let elapsed_str = if has_dur {
            fmt_mmss(state.media_position_secs)
        } else {
            "—:—".to_string()
        };
        let total_str = if has_dur {
            fmt_mmss(state.media_duration_secs)
        } else {
            "—:—".to_string()
        };

        p.text(
            &elapsed_str,
            RectF::new(card.x + 12.0, seek_r.y - 4.0, 34.0, 15.0),
            TextStyle::MicroCaps,
            TXT_MUTED,
            AlignH::Left,
            false,
        );
        p.text(
            &total_str,
            RectF::new(card.right() - 46.0, seek_r.y - 4.0, 34.0, 15.0),
            TextStyle::MicroCaps,
            TXT_MUTED,
            AlignH::Right,
            false,
        );

        let seek_hov = has_dur
            && state.media_can_seek
            && (self.dragging_slider == Some(DragSlider::MediaSeek)
                || self
                    .mouse
                    .map(|(x, y)| seek_r.inset(-6.0).contains(x, y))
                    .unwrap_or(false));
        let bar_h = if seek_hov { 4.6 } else { 3.4 };
        let bar = RectF::new(seek_r.x, seek_r.cy() - bar_h * 0.5, seek_r.w, bar_h);
        p.fill_solid_round(bar, bar_h * 0.5, col(255, 255, 255, 0.14));
        if has_dur && seek_frac > 0.004 {
            let fw = (bar.w * seek_frac).clamp(bar_h, bar.w);
            let fill = RectF::new(bar.x, bar.y, fw, bar.h);
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: IOS_BLUE,
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: IOS_CYAN,
                },
            ];
            p.fill_linear_round(
                fill,
                bar_h * 0.5,
                pt(fill.x, fill.y),
                pt(fill.right(), fill.y),
                &stops,
            );
            if seek_hov {
                let kx = bar.x + fw;
                p.fill_circle(kx, bar.cy(), 4.5, col(255, 255, 255, 1.0));
            }
        }

        // Subtle glass divider between Now Playing & Volume
        p.line(
            card.x + 12.0,
            card.y + 62.5,
            card.right() - 12.0,
            card.y + 62.5,
            col(255, 255, 255, 0.10),
            0.9,
        );

        // --- Row 3: Volume Header + Refresh + Mute ---
        let btn_vol_ref = Self::overview_vol_refresh_rect();
        let btn_mute = Self::overview_mute_rect();
        let vol_r = Self::overview_vol_rect();

        let vol_hdr_y = btn_vol_ref.y;
        let icon_x = card.x + 20.0;
        let icon_y = btn_vol_ref.cy();
        if state.airpods_muted {
            p.icon_speaker_muted(icon_x, icon_y, 11.5, IOS_CORAL);
        } else {
            p.icon_speaker(icon_x, icon_y, 11.5, IOS_CYAN);
        }

        let vol_pct = (state.airpods_volume.clamp(0.0, 1.0) * 100.0).round() as u8;
        // Volume and mute act on the AirPods, so they're inactive until connected.
        let enabled = state.connected_audio;
        let vol_label = if !enabled {
            "Volume • Not connected".to_string()
        } else if state.airpods_muted {
            format!("Muted • {}%", vol_pct)
        } else {
            format!("Volume • {}%", vol_pct)
        };
        p.text(
            &vol_label,
            RectF::new(card.x + 33.0, vol_hdr_y + 1.0, 140.0, 22.0),
            TextStyle::CardHeader,
            if enabled && !state.airpods_muted {
                TXT_PRIMARY
            } else {
                TXT_MUTED
            },
            AlignH::Left,
            true,
        );

        // Refresh Volume circular button
        let vref_hov = self
            .mouse
            .map(|(x, y)| btn_vol_ref.contains(x, y))
            .unwrap_or(false);
        p.fill_solid_round(
            btn_vol_ref,
            12.0,
            col(255, 255, 255, if vref_hov { 0.18 } else { 0.08 }),
        );
        p.stroke_solid_round(
            btn_vol_ref,
            12.0,
            col(255, 255, 255, if vref_hov { 0.34 } else { 0.18 }),
            0.9,
        );
        p.icon_refresh(
            btn_vol_ref.cx(),
            btn_vol_ref.cy(),
            5.0,
            if vref_hov { IOS_CYAN } else { TXT_SECONDARY },
        );

        // Mute / Unmute pill (inactive while the AirPods aren't connected)
        let mute_hov = self
            .mouse
            .map(|(x, y)| enabled && btn_mute.contains(x, y))
            .unwrap_or(false);
        let muted = enabled && state.airpods_muted;
        p.fill_solid_round(
            btn_mute,
            12.0,
            if muted {
                col(255, 69, 58, if mute_hov { 0.36 } else { 0.24 })
            } else {
                col(255, 255, 255, if mute_hov { 0.17 } else { 0.08 })
            },
        );
        p.stroke_solid_round(
            btn_mute,
            12.0,
            if muted {
                IOS_CORAL
            } else {
                col(255, 255, 255, if mute_hov { 0.34 } else { 0.20 })
            },
            0.9,
        );
        p.text(
            if muted { "Unmute" } else { "Mute" },
            btn_mute,
            TextStyle::CaptionMedium,
            if muted {
                IOS_CORAL
            } else if enabled {
                TXT_PRIMARY
            } else {
                TXT_MUTED
            },
            AlignH::Center,
            false,
        );

        // --- Row 4: Volume Slider ---
        if enabled {
            self.render_capsule_slider(
                p,
                vol_r,
                state.airpods_volume.clamp(0.0, 1.0),
                if state.airpods_muted {
                    col(130, 140, 162, 0.72)
                } else {
                    IOS_BLUE
                },
                self.dragging_slider == Some(DragSlider::OverviewVolume),
            );
        } else {
            // Bare track, no level or knob.
            let track = RectF::new(vol_r.x, vol_r.cy() - 4.0, vol_r.w, 8.0);
            p.fill_solid_round(track, 4.0, col(8, 10, 18, 0.40));
            p.stroke_solid_round(track, 4.0, col(255, 255, 255, 0.08), 0.8);
        }
    }

    // ========================================================================
    // Tab 2: AirPlay Audio Output Switcher
    // ========================================================================

    fn render_audio_tab(
        &self,
        p: &D2DPainter,
        state: &AirPodsState,
        endpoints: &[AudioEndpointInfo],
        phase: f32,
    ) {
        // 1. Dedicated AirPlay & Speakers Output Switcher (`14, 98, 340, 346` — up to 5 devices)
        let card = RectF::new(14.0, 98.0, MAIN_W - 28.0, 346.0);
        p.draw_liquid_card(card, 20.0, self.mouse, 0.0, None);

        p.text(
            "Audio Output",
            RectF::new(28.0, 108.0, 190.0, 24.0),
            TextStyle::CardHeader,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );

        let btn_ref = Self::audio_refresh_rect();
        let ref_hov = self
            .mouse
            .map(|(x, y)| btn_ref.contains(x, y))
            .unwrap_or(false);
        p.fill_solid_round(
            btn_ref,
            12.0,
            col(255, 255, 255, if ref_hov { 0.18 } else { 0.08 }),
        );
        p.stroke_solid_round(
            btn_ref,
            12.0,
            col(255, 255, 255, if ref_hov { 0.34 } else { 0.20 }),
            0.9,
        );
        p.icon_refresh(
            btn_ref.x + 14.0,
            btn_ref.cy(),
            5.2,
            if ref_hov { IOS_CYAN } else { TXT_PRIMARY },
        );
        p.text(
            "Refresh",
            RectF::new(btn_ref.x + 22.0, btn_ref.y, btn_ref.w - 26.0, btn_ref.h),
            TextStyle::CaptionMedium,
            TXT_PRIMARY,
            AlignH::Center,
            false,
        );

        if endpoints.is_empty() {
            p.text(
                "No active audio playback devices detected.",
                RectF::new(28.0, 250.0, card.w - 28.0, 28.0),
                TextStyle::BodyRegular,
                TXT_MUTED,
                AlignH::Center,
                false,
            );
        } else {
            for (i, ep) in endpoints.iter().take(5).enumerate() {
                let row = RectF::new(24.0, 144.0 + (i as f32) * 56.0, MAIN_W - 48.0, 48.0);
                let hov = self.mouse.map(|(x, y)| row.contains(x, y)).unwrap_or(false);

                let bg = if ep.is_default {
                    col(10, 132, 255, 0.24)
                } else if hov {
                    col(255, 255, 255, 0.12)
                } else {
                    col(255, 255, 255, 0.05)
                };
                p.fill_solid_round(row, 14.0, bg);
                p.stroke_solid_round(
                    row,
                    14.0,
                    if ep.is_default {
                        IOS_BLUE_LIGHT
                    } else if hov {
                        col(255, 255, 255, 0.28)
                    } else {
                        col(255, 255, 255, 0.13)
                    },
                    1.0,
                );

                // Device Icon Circle
                let ic_x = row.x + 23.0;
                let ic_y = row.cy();
                if ep.is_default {
                    p.fill_radial_glow(ic_x, ic_y, 18.0, 18.0, col(10, 132, 255, 0.28));
                }
                p.fill_circle(
                    ic_x,
                    ic_y,
                    13.5,
                    if ep.is_default {
                        IOS_BLUE
                    } else {
                        col(255, 255, 255, 0.11)
                    },
                );
                let is_pods = ep.name.to_lowercase().contains("airpods")
                    || ep.name.to_lowercase().contains("beats");
                if is_pods {
                    p.icon_airpods(ic_x, ic_y, 12.5, TXT_PRIMARY);
                } else {
                    p.icon_speaker(ic_x, ic_y, 12.5, TXT_PRIMARY);
                }

                p.text(
                    &ep.name,
                    RectF::new(row.x + 44.0, row.y, row.w - 86.0, row.h),
                    if ep.is_default {
                        TextStyle::BodySemibold
                    } else {
                        TextStyle::BodyRegular
                    },
                    TXT_PRIMARY,
                    AlignH::Left,
                    true,
                );

                if ep.is_default {
                    p.icon_equalizer(row.right() - 34.0, ic_y, 11.5, IOS_CYAN, phase, true);
                    p.icon_check(row.right() - 15.0, ic_y, 6.2, IOS_CYAN);
                }
            }
        }

        // 2. Proximity Signal Card (`14, 454, 340, 70` — single dedicated home for BLE telemetry)
        let tele = RectF::new(14.0, 454.0, MAIN_W - 28.0, 70.0);
        p.draw_liquid_card(tele, 18.0, self.mouse, 0.0, None);
        p.text(
            "Proximity Signal",
            RectF::new(tele.x + 14.0, tele.y + 14.0, 230.0, 18.0),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );
        let sig_txt = if state.rssi > -100 {
            format!("{} dBm  •  Passive BLE", state.rssi)
        } else {
            "Waiting for AirPods broadcast…".to_string()
        };
        p.text(
            &sig_txt,
            RectF::new(tele.x + 14.0, tele.y + 36.0, 265.0, 16.0),
            TextStyle::CaptionMuted,
            TXT_SECONDARY,
            AlignH::Left,
            false,
        );
        p.icon_signal_bars(
            tele.right() - 18.0,
            tele.cy(),
            state.rssi,
            if state.rssi > -100 {
                IOS_GREEN
            } else {
                TXT_MUTED
            },
            col(255, 255, 255, 0.16),
        );
    }

    #[allow(dead_code)]
    fn render_ios_switch_row(
        &self,
        p: &D2DPainter,
        r: RectF,
        title: &str,
        sub: &str,
        anim_val: f32,
    ) {
        let hovered = self.mouse.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
        if hovered {
            p.fill_solid_round(
                RectF::new(r.x - 6.0, r.y + 2.0, r.w + 12.0, r.h - 4.0),
                10.0,
                col(255, 255, 255, 0.055),
            );
        }

        p.text(
            title,
            RectF::new(r.x, r.y + 3.0, r.w - 52.0, 18.0),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );
        p.text(
            sub,
            RectF::new(r.x, r.y + 20.0, r.w - 52.0, 16.0),
            TextStyle::CaptionMuted,
            TXT_SECONDARY,
            AlignH::Left,
            false,
        );

        // iOS Spring Toggle Pill (`40 x 23`)
        let t = anim_val.clamp(0.0, 1.0);
        let sw = RectF::new(r.right() - 40.0, r.cy() - 11.5, 40.0, 23.0);
        let bg = lerp_col(col(255, 255, 255, 0.16), IOS_GREEN, t);
        p.fill_solid_round(sw, 11.5, bg);
        p.stroke_solid_round(sw, 11.5, col(255, 255, 255, 0.26), 0.9);

        let knob_x = sw.x + 11.5 + t * (sw.w - 23.0);
        p.fill_circle(knob_x, sw.cy() + 1.0, 9.2, col(0, 0, 0, 0.28));
        p.fill_circle(knob_x, sw.cy(), 9.2, col(255, 255, 255, 1.0));
    }

    fn render_capsule_slider(
        &self,
        p: &D2DPainter,
        r: RectF,
        norm: f32,
        accent: D2D1_COLOR_F,
        active_drag: bool,
    ) {
        let t = norm.clamp(0.0, 1.0);
        let hovered = active_drag
            || self
                .mouse
                .map(|(x, y)| r.inset(-5.0).contains(x, y))
                .unwrap_or(false);

        let track_h = 8.0;
        let track = RectF::new(r.x, r.cy() - track_h * 0.5, r.w, track_h);
        p.fill_solid_round(track, 4.0, col(8, 12, 22, 0.28));
        p.stroke_solid_round(
            track,
            4.0,
            col(255, 255, 255, if hovered { 0.22 } else { 0.13 }),
            0.85,
        );

        // Floating glass thumb center aligned strictly to `t`
        let kx = track.x + 4.0 + t * (track.w - 8.0);

        // Always render an accurate progress bar: cleanly empty at 0%, smooth gradient fill up to thumb
        if t > 0.004 {
            let fill_w = (kx - track.x + 4.0).clamp(track_h, track.w);
            let fill = RectF::new(track.x, track.y, fill_w, track.h);
            let end_col = lerp_col(accent, IOS_CYAN, 0.65);
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: accent,
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: end_col,
                },
            ];
            p.fill_linear_round(
                fill,
                4.0,
                pt(fill.x, fill.y),
                pt(fill.right(), fill.y),
                &stops,
            );
            // Crisp specular top highlight inside filled progress bar
            if fill_w > 12.0 {
                p.line(
                    fill.x + 4.0,
                    fill.y + 1.2,
                    fill.right() - 4.0,
                    fill.y + 1.2,
                    col(255, 255, 255, 0.34),
                    0.8,
                );
            }
        }

        // Floating glass thumb with soft hover/drag halo
        if hovered {
            p.fill_radial_glow(
                kx,
                track.cy(),
                14.0,
                14.0,
                D2D1_COLOR_F {
                    a: if active_drag { 0.38 } else { 0.22 },
                    ..accent
                },
            );
        }
        let thumb_r = if active_drag { 8.0 } else { 7.4 };
        p.fill_circle(kx, track.cy() + 1.2, thumb_r + 0.3, col(0, 0, 0, 0.35));
        p.fill_circle(kx, track.cy(), thumb_r, col(255, 255, 255, 1.0));
    }

    fn render_small_pill(
        &self,
        p: &D2DPainter,
        r: RectF,
        label: &str,
        accent: Option<D2D1_COLOR_F>,
    ) {
        let hov = self.mouse.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
        let fill = match accent {
            Some(ac) => D2D1_COLOR_F {
                a: if hov { 0.85 } else { 0.68 },
                ..ac
            },
            None => col(255, 255, 255, if hov { 0.16 } else { 0.09 }),
        };
        p.fill_solid_round(r, 14.0, fill);
        p.stroke_solid_round(r, 14.0, col(255, 255, 255, 0.25), 0.9);
        p.text(
            label,
            r,
            TextStyle::CaptionMedium,
            TXT_PRIMARY,
            AlignH::Center,
            true,
        );
    }

    // ========================================================================
    // Floating iOS Continuity Case Proximity Sheet (`296 x 252`)
    // ========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn render_case_popup(
        &self,
        p: &D2DPainter,
        state: &AirPodsState,
        elapsed: f32,
        duration: f32,
        show_countdown: bool,
        mouse: Option<(f32, f32)>,
        has_gpu_backdrop: bool,
    ) {
        if !has_gpu_backdrop {
            p.clear_transparent();
        }

        // Single airy sheet of Liquid Glass (24px iPhone corners) or Windows 11 Acrylic (8px native corners)
        let pop_th = crate::glass_theme::current();
        let pop_radius = if pop_th.is_acrylic { 8.0 } else { 24.0 };
        let card = RectF::new(0.0, 0.0, POPUP_W, POPUP_H);
        p.draw_liquid_card(card, pop_radius, mouse, 0.06, None);

        // Header + Dismiss Circle
        p.text(
            &state.device_name,
            RectF::new(36.0, card.y + 12.0, card.w - 72.0, 22.0),
            TextStyle::PopupTitle,
            TXT_PRIMARY,
            AlignH::Center,
            true,
        );
        p.text(
            state.model.display_name(),
            RectF::new(36.0, card.y + 32.0, card.w - 72.0, 14.0),
            TextStyle::CaptionMuted,
            TXT_SECONDARY,
            AlignH::Center,
            true,
        );

        let close_r = RectF::new(card.right() - 36.0, card.y + 12.0, 24.0, 24.0);
        let cl_hov = mouse.map(|(x, y)| close_r.contains(x, y)).unwrap_or(false);
        p.draw_glass_button(close_r, 12.0, cl_hov);
        p.icon_close(
            close_r.cx(),
            close_r.cy(),
            5.0,
            if cl_hov { TXT_PRIMARY } else { TXT_SECONDARY },
        );

        // Studio 3D AirPods + Silk Waves + Smooth Hinged Case-Open Spring Animation!
        let stage = RectF::new(card.x + 10.0, card.y + 50.0, card.w - 20.0, 96.0);
        p.draw_spatial_silk_waves(stage, state.listening_mode, true, elapsed * 2.0);
        let bob = (elapsed * 2.4).sin() * 2.4;
        let open_curve = if state.case_lid_open {
            1.0 - (1.0 - (elapsed / 0.52).clamp(0.0, 1.0)).powi(3)
        } else {
            0.0
        };
        let l_dock = if state.left_in_case { 1.0 } else { 0.0 };
        let r_dock = if state.right_in_case { 1.0 } else { 0.0 };
        p.draw_studio_airpods_stage(
            stage,
            state.model,
            bob,
            state.case_charging,
            open_curve,
            l_dock,
            r_dock,
        );

        // 3 Radial Battery Rings
        let cw = (card.w - 20.0) / 3.0;
        let sweep = (elapsed / 0.45).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - sweep).powi(3);
        self.render_radial_battery(
            p,
            RectF::new(card.x + 10.0, card.y + 154.0, cw, 64.0),
            "Left",
            state.left_battery,
            (state.left_battery.unwrap_or(0) as f32 / 100.0) * ease,
            state.left_charging,
            state.left_in_ear,
            state.left_in_case,
        );
        self.render_radial_battery(
            p,
            RectF::new(card.x + 10.0 + cw, card.y + 154.0, cw, 64.0),
            "Case",
            state.case_battery,
            (state.case_battery.unwrap_or(0) as f32 / 100.0) * ease,
            state.case_charging,
            false,
            false,
        );
        self.render_radial_battery(
            p,
            RectF::new(card.x + 10.0 + cw * 2.0, card.y + 154.0, cw, 64.0),
            "Right",
            state.right_battery,
            (state.right_battery.unwrap_or(0) as f32 / 100.0) * ease,
            state.right_charging,
            state.right_in_ear,
            state.right_in_case,
        );

        // Always-accurate Liquid Shimmer Progress Bar at Bottom (with frosted track)
        let track_w = card.w - 76.0;
        let track = RectF::new(
            card.cx() - track_w * 0.5,
            card.bottom() - 10.0,
            track_w,
            3.2,
        );
        p.fill_solid_round(track, 1.6, col(255, 255, 255, 0.14));

        let frac = if show_countdown {
            (1.0 - elapsed / duration.max(0.1)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let fil_w = track_w * frac;
        if fil_w > 2.0 {
            let fil = RectF::new(track.x, track.y, fil_w, track.h);
            let bar_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: IOS_BLUE,
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: IOS_CYAN,
                },
            ];
            p.fill_linear_round(
                fil,
                1.6,
                pt(fil.x, fil.y),
                pt(fil.right(), fil.y),
                &bar_stops,
            );
        }
    }
}

fn fmt_mmss(secs: f32) -> String {
    let total = secs.max(0.0).floor() as u32;
    let mins = total / 60;
    let rem = total % 60;
    format!("{mins}:{rem:02}")
}
