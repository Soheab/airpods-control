//! Apple iOS 26 "Liquid Glass" Control Center & Continuity Popup UI (`Direct2D` + `Spring` Physics).
//!
//! Zero external GUI crates, zero emojis, subpixel `Segoe UI Variable` typography,
//! cursor-reactive specular glass cards, interactive Control Center Bento tiles, and tactile capsule sliders.

use crate::config::AppConfig;
use crate::d2d_canvas::{col, lerp_col, pt, AlignH, D2DPainter, RectF, Spring, TextStyle};
use crate::protocol::{AirPodsState, ListeningMode};
use crate::win_integration::AudioEndpointInfo;
use std::cell::Cell;
use std::time::{Duration, Instant};

mod controls;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP};

pub const MAIN_W: f32 = 368.0;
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
fn visible_tabs(state: &AirPodsState) -> Vec<ActiveTab> {
    let mut tabs = vec![ActiveTab::Overview];
    if controls::controls_available(state) {
        tabs.push(ActiveTab::Controls);
    }
    tabs.extend([ActiveTab::AudioOutput, ActiveTab::Settings]);
    tabs
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragSlider {
    LowBattery,
    MinRssi,
    AirPodsVolume,
    RemoveToPauseDelay,
    AdaptiveLevel,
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
    SetListeningMode(ListeningMode),
    SetConversationAwareness(bool),
    /// Change an AirPods setting over AAP and remember it (`protocol::control` id, value).
    SetAapControl(u8, [u8; 4]),
    TriggerTestPopup,
    #[allow(dead_code)]
    CycleSerialPort,
    ToggleSerialBridge,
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

const TXT_PRIMARY: D2D1_COLOR_F = col(248, 250, 255, 0.98);
const TXT_SECONDARY: D2D1_COLOR_F = col(174, 184, 206, 0.90);
const TXT_MUTED: D2D1_COLOR_F = col(122, 132, 156, 0.82);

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
    /// Adaptive slider track and last value sent, while it is being dragged.
    adaptive_drag: Option<(RectF, u8)>,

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
    pub sw_lowbat: Spring,
    pub sw_conv: Spring,
    pub hover_cta: Spring,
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
            adaptive_drag: None,
            start_instant: now,
            last_step: now,
            active_anim_until: now + Duration::from_millis(1600),
            confirm_disconnect_until: None,
            tab_pill: Spring::bouncy(0.0),
            anc_pill: Spring::bouncy(0.0),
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
            sw_lowbat: Spring::bouncy(if cfg.low_battery_notifications {
                1.0
            } else {
                0.0
            }),
            sw_conv: Spring::bouncy(0.0),
            hover_cta: Spring::new(0.0),
            lid_open: Spring::bouncy(0.0),
            left_dock: Spring::bouncy(0.0),
            right_dock: Spring::bouncy(0.0),
        }
    }

    /// Zero-animation ultra-low-CPU mode: snaps springs immediately on the next single repaint.
    pub fn wake_animations(&mut self, _duration_ms: u64) {
        self.last_step = Instant::now();
    }

    pub fn on_window_shown(&mut self, state: &AirPodsState, cfg: &AppConfig) {
        self.update_user_checked = false;
        self.sync_targets(state, cfg);
        self.snap_all_springs();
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
            &mut self.sw_lowbat,
            &mut self.sw_conv,
            &mut self.hover_cta,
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
            ActiveTab::Overview => 426.0,
            ActiveTab::Controls => controls::controls_window_height(state),
            ActiveTab::AudioOutput => 504.0,
            ActiveTab::Settings => MAIN_H,
        }
    }

    pub fn sync_targets(&mut self, state: &AirPodsState, cfg: &AppConfig) {
        self.active_tab = self.shown_tab(state);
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

    /// Snaps all springs directly to their targets (zero 60 FPS animation loop -> 0.00% CPU!).
    pub fn step_physics(&mut self, state: &AirPodsState, cfg: &AppConfig) -> bool {
        let now = Instant::now();
        self.last_step = now;

        self.sync_targets(state, cfg);

        let cta_rect = RectF::new(26.0, 266.0, MAIN_W - 52.0, 34.0);
        let cta_hovered = self.active_tab == ActiveTab::Overview
            && self
                .mouse
                .map(|(mx, my)| cta_rect.contains(mx, my))
                .unwrap_or(false);
        self.hover_cta
            .set_target(if cta_hovered { 1.0 } else { 0.0 });

        self.snap_all_springs();

        if let Some(until) = self.confirm_disconnect_until {
            if now >= until {
                self.confirm_disconnect_until = None;
            }
        }

        self.dragging_slider.is_some() || self.confirm_disconnect_until.is_some()
    }

    pub fn phase_time(&self) -> f32 {
        if Instant::now() < self.active_anim_until {
            self.start_instant.elapsed().as_secs_f32()
        } else {
            // Smoothly freeze phase when parked so static frames never jitter
            0.65
        }
    }

    // ========================================================================
    // Pointer Input & Hit-Testing (DIP Coordinates)
    // ========================================================================

    pub fn on_mouse_move(
        &mut self,
        mx: f32,
        my: f32,
        cfg: &mut AppConfig,
        actions: &mut Vec<UiAction>,
    ) {
        self.mouse = Some((mx, my));
        // Brief 350ms refraction wakeup while moving pointer over Liquid Glass
        self.wake_animations(350);

        match self.dragging_slider {
            Some(DragSlider::AdaptiveLevel) => self.drag_adaptive(mx, actions),
            Some(slider) => self.apply_slider_drag(slider, mx, cfg, actions),
            None => {}
        }
    }

    pub fn on_mouse_leave(&mut self) {
        self.mouse = None;
        self.dragging_slider = None;
        self.mouse_down = false;
        self.wake_animations(250);
    }

    pub fn on_mouse_up(&mut self) {
        self.mouse_down = false;
        self.dragging_slider = None;
        self.adaptive_drag = None;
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

        // 2. Segmented Tab Control (`x: 14, y: 58, w: 340, h: 32`)
        let seg_bar = RectF::new(14.0, 58.0, MAIN_W - 28.0, 32.0);
        if seg_bar.contains(mx, my) {
            let tabs = visible_tabs(state);
            let n = tabs.len();
            let idx = (((mx - seg_bar.x) / (seg_bar.w / n as f32)).floor() as usize).min(n - 1);
            let next_tab = tabs[idx];
            if self.active_tab != next_tab {
                self.active_tab = next_tab;
                if next_tab == ActiveTab::AudioOutput {
                    actions.push(UiAction::RefreshAudioEndpoints);
                }
            }
            return;
        }

        // 3. Per-Tab Interactive Hit Testing
        match self.shown_tab(state) {
            ActiveTab::Overview => {
                // Connect / Disconnect Capsule (`26, 266, 316, 34`) with 2-step confirmation on Disconnect!
                let cta = RectF::new(26.0, 266.0, MAIN_W - 52.0, 34.0);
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

                // Bento Tile 1: Ear Detection (`14, 326, 166, 86`)
                let bento_l = RectF::new(14.0, 326.0, 166.0, 86.0);
                if bento_l.contains(mx, my) {
                    cfg.auto_ear_detection = !cfg.auto_ear_detection;
                    actions.push(UiAction::SaveConfig);
                    return;
                }

                // Bento Tile 2: Case Proximity Sheet (`188, 326, 166, 86`)
                let bento_r = RectF::new(188.0, 326.0, 166.0, 86.0);
                if bento_r.contains(mx, my) {
                    cfg.show_case_popup = !cfg.show_case_popup;
                    actions.push(UiAction::SaveConfig);
                }
            }
            ActiveTab::Controls => {
                self.controls_on_left_down(mx, my, state, actions);
            }
            ActiveTab::AudioOutput => {
                // The volume card is inactive until the AirPods are connected.
                let vol_card = RectF::new(14.0, 98.0, MAIN_W - 28.0, 66.0);
                if !state.connected_audio && vol_card.contains(mx, my) {
                    return;
                }

                // Play / Pause Pill (`MAIN_W - 164, 108, 62, 24`)
                let btn_play = RectF::new(MAIN_W - 164.0, 108.0, 62.0, 24.0);
                if btn_play.contains(mx, my) {
                    actions.push(UiAction::ToggleMediaPlayPause);
                    return;
                }

                // Mute / Unmute Pill (`MAIN_W - 96, 108, 70, 24`)
                let btn_mute = RectF::new(MAIN_W - 96.0, 108.0, 70.0, 24.0);
                if btn_mute.contains(mx, my) {
                    actions.push(UiAction::ToggleAirPodsMute);
                    return;
                }

                // AirPods Volume Slider (`26, 138, MAIN_W - 52, 18`)
                let vol_r = Self::slider_volume_rect();
                if vol_r.inset(-6.0).contains(mx, my) {
                    self.dragging_slider = Some(DragSlider::AirPodsVolume);
                    self.apply_slider_drag(DragSlider::AirPodsVolume, mx, cfg, actions);
                    return;
                }

                let btn_refresh = RectF::new(MAIN_W - 96.0, 182.0, 70.0, 24.0);
                if btn_refresh.contains(mx, my) {
                    actions.push(UiAction::RefreshAudioEndpoints);
                    return;
                }

                for (i, ep) in endpoints.iter().take(4).enumerate() {
                    let row = RectF::new(24.0, 218.0 + (i as f32) * 52.0, MAIN_W - 48.0, 45.0);
                    if row.contains(mx, my) && !ep.is_default {
                        actions.push(UiAction::SelectAudioEndpoint(ep.id.clone()));
                        return;
                    }
                }
            }
            ActiveTab::Settings => {
                // Card 1: General & Audio (4 toggle rows, 40px each)
                if RectF::new(24.0, 100.0, MAIN_W - 48.0, 40.0).contains(mx, my) {
                    cfg.run_on_startup = !cfg.run_on_startup;
                    actions.push(UiAction::SaveConfig);
                    return;
                }
                if RectF::new(24.0, 140.0, MAIN_W - 48.0, 40.0).contains(mx, my) {
                    cfg.auto_switch_audio_output = !cfg.auto_switch_audio_output;
                    actions.push(UiAction::SaveConfig);
                    return;
                }
                if RectF::new(24.0, 180.0, MAIN_W - 48.0, 40.0).contains(mx, my) {
                    cfg.single_airpod_mode = !cfg.single_airpod_mode;
                    actions.push(UiAction::SaveConfig);
                    return;
                }
                if RectF::new(24.0, 220.0, MAIN_W - 48.0, 40.0).contains(mx, my) {
                    cfg.stay_paused_if_manual = !cfg.stay_paused_if_manual;
                    actions.push(UiAction::SaveConfig);
                    return;
                }

                // Card 3: Updates
                if crate::updater::BUILD_COMMIT.is_some()
                    && Self::commit_link_rect().contains(mx, my)
                {
                    actions.push(UiAction::OpenBuildCommit);
                    return;
                }
                if Self::update_button_rect().inset(-4.0).contains(mx, my) {
                    match self.shown_update_status() {
                        UpdateUiStatus::Checking => {}
                        UpdateUiStatus::Available(_) => actions.push(UiAction::InstallUpdate),
                        _ => actions.push(UiAction::CheckForUpdates),
                    }
                    return;
                }

                // Card 2: Tuning & Alerts
                if RectF::new(24.0, 272.0, MAIN_W - 48.0, 40.0).contains(mx, my) {
                    cfg.low_battery_notifications = !cfg.low_battery_notifications;
                    actions.push(UiAction::SaveConfig);
                    return;
                }

                let sl_bat = Self::slider_low_bat_rect();
                if sl_bat.inset(-5.0).contains(mx, my) {
                    self.dragging_slider = Some(DragSlider::LowBattery);
                    self.apply_slider_drag(DragSlider::LowBattery, mx, cfg, actions);
                    return;
                }

                let sl_delay = Self::slider_pause_delay_rect();
                if sl_delay.inset(-5.0).contains(mx, my) {
                    self.dragging_slider = Some(DragSlider::RemoveToPauseDelay);
                    self.apply_slider_drag(DragSlider::RemoveToPauseDelay, mx, cfg, actions);
                    return;
                }

                let sl_rssi = Self::slider_rssi_rect();
                if sl_rssi.inset(-5.0).contains(mx, my) {
                    self.dragging_slider = Some(DragSlider::MinRssi);
                    self.apply_slider_drag(DragSlider::MinRssi, mx, cfg, actions);
                    return;
                }

                // Quit Pill (`MAIN_W - 82, 496, 68, 28`)
                if RectF::new(MAIN_W - 82.0, 496.0, 68.0, 28.0).contains(mx, my) {
                    actions.push(UiAction::QuitApp);
                }
            }
        }
    }

    fn slider_low_bat_rect() -> RectF {
        RectF::new(26.0, 335.0, MAIN_W - 52.0, 18.0)
    }

    fn slider_pause_delay_rect() -> RectF {
        RectF::new(26.0, 373.0, MAIN_W - 52.0, 18.0)
    }

    fn slider_rssi_rect() -> RectF {
        RectF::new(26.0, 411.0, MAIN_W - 52.0, 18.0)
    }

    /// The update status as the card shows it: "Checking" while a manual check is held.
    fn shown_update_status(&self) -> &UpdateUiStatus {
        match self.update_checking_until {
            Some(until) if Instant::now() < until => &UpdateUiStatus::Checking,
            _ => &self.update_status,
        }
    }

    /// "build abc1234" link next to the Updates title.
    fn commit_link_rect() -> RectF {
        RectF::new(90.0, 448.0, 96.0, 16.0)
    }

    /// Check / Install pill in the Updates card.
    fn update_button_rect() -> RectF {
        RectF::new(MAIN_W - 26.0 - 96.0, 452.0, 96.0, 28.0)
    }

    fn slider_volume_rect() -> RectF {
        RectF::new(26.0, 138.0, MAIN_W - 52.0, 18.0)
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
                let r = Self::slider_low_bat_rect();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                let val = (5.0 + t * 35.0).round() as u8;
                if cfg.low_battery_threshold != val {
                    cfg.low_battery_threshold = val;
                    actions.push(UiAction::SaveConfig);
                }
            }
            DragSlider::MinRssi => {
                let r = Self::slider_rssi_rect();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                let val = (-95.0 + t * 50.0).round() as i16;
                if cfg.min_rssi_dbm != val {
                    cfg.min_rssi_dbm = val;
                    actions.push(UiAction::SaveConfig);
                }
            }
            DragSlider::AirPodsVolume => {
                let r = Self::slider_volume_rect();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                actions.push(UiAction::SetAirPodsVolume(t));
            }
            // Handled by `drag_adaptive`, which also needs `&mut self`.
            DragSlider::AdaptiveLevel => {}
            DragSlider::RemoveToPauseDelay => {
                let r = Self::slider_pause_delay_rect();
                let t = ((mx - r.x) / r.w).clamp(0.0, 1.0);
                // Snap to 100ms increments (0.0s .. 3.0s)
                let val = ((t * 30.0).round() as u32) * 100;
                if cfg.remove_to_pause_delay_ms != val {
                    cfg.remove_to_pause_delay_ms = val;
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
    ) {
        p.clear_transparent();

        // The window is sized to this same height before painting (see `window_height`).
        let shell = RectF::new(0.0, 0.0, MAIN_W, self.window_height(state));
        let phase = self.phase_time();

        // 1. Translucent Obsidian-Sapphire Liquid Glass Backdrop + Aurora Light Orbs
        p.fill_solid_round(shell, 14.0, col(11, 14, 22, 0.68));

        let orb_x1 = MAIN_W * (0.26 + 0.06 * (phase * 0.7).sin());
        let orb_x2 = MAIN_W * (0.76 - 0.06 * (phase * 0.6).cos());
        p.fill_radial_glow(
            orb_x1,
            95.0,
            135.0,
            105.0,
            if state.connected_audio {
                col(10, 132, 255, 0.16)
            } else {
                col(94, 92, 230, 0.12)
            },
        );
        p.fill_radial_glow(
            orb_x2,
            150.0,
            115.0,
            95.0,
            if state.connected_audio {
                col(48, 209, 88, 0.11)
            } else {
                col(100, 210, 255, 0.10)
            },
        );

        // Top iOS Grabber Handle Pill
        p.fill_solid_round(
            RectF::new(MAIN_W * 0.5 - 17.0, 5.0, 34.0, 3.2),
            1.6,
            col(255, 255, 255, 0.22),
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

        // Subtle outer glass specular frame
        p.stroke_solid_round(shell.inset(0.5), 13.5, col(255, 255, 255, 0.14), 1.0);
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

        // Circular Frosted Glass Icon Buttons (Sparkle Preview + Hide)
        let btn_sparkle = RectF::new(MAIN_W - 76.0, 16.0, 28.0, 28.0);
        let hov_sp = self
            .mouse
            .map(|(x, y)| btn_sparkle.contains(x, y))
            .unwrap_or(false);
        p.fill_solid_round(
            btn_sparkle,
            14.0,
            col(255, 255, 255, if hov_sp { 0.18 } else { 0.09 }),
        );
        p.stroke_solid_round(btn_sparkle, 14.0, col(255, 255, 255, 0.24), 1.0);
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
        p.fill_solid_round(
            btn_close,
            14.0,
            col(255, 255, 255, if hov_cl { 0.18 } else { 0.09 }),
        );
        p.stroke_solid_round(btn_close, 14.0, col(255, 255, 255, 0.24), 1.0);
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
        let bar = RectF::new(14.0, 58.0, MAIN_W - 28.0, 32.0);
        p.fill_solid_round(bar, 16.0, col(8, 10, 18, 0.52));
        p.stroke_solid_round(bar, 16.0, col(255, 255, 255, 0.12), 1.0);

        let inner = bar.inset(3.0);
        let seg_w = inner.w / n;
        let thumb_x = inner.x + self.tab_pill.pos.clamp(-0.1, n - 0.9) * seg_w;
        let thumb = RectF::new(thumb_x, inner.y, seg_w, inner.h);

        let lens_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: col(255, 255, 255, 0.24),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: col(90, 106, 142, 0.28),
            },
        ];
        p.fill_linear_round(
            thumb,
            13.0,
            pt(thumb.x, thumb.y),
            pt(thumb.x, thumb.bottom()),
            &lens_stops,
        );
        p.stroke_solid_round(thumb, 13.0, col(255, 255, 255, 0.36), 1.0);

        for (i, tab) in tabs.iter().enumerate() {
            let cell = RectF::new(inner.x + (i as f32) * seg_w, inner.y, seg_w, inner.h);
            let active = self.active_tab == *tab;
            p.text(
                tab.label(),
                cell,
                if active {
                    TextStyle::BodySemibold
                } else {
                    TextStyle::BodyRegular
                },
                if active { TXT_PRIMARY } else { TXT_SECONDARY },
                AlignH::Center,
                false,
            );
        }
    }

    fn render_overview_tab(&self, p: &D2DPainter, state: &AirPodsState, phase: f32) {
        // 1. Studio Hero Card (`14, 98, 340, 214`)
        let hero = RectF::new(14.0, 98.0, MAIN_W - 28.0, 214.0);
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
        );
        self.render_radial_battery(
            p,
            RectF::new(hero.x + 10.0 + col_w, hero.y + 96.0, col_w, 64.0),
            "Case",
            state.case_battery,
            self.bat_case.pos,
            state.case_charging,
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
        );

        // Primary Liquid Glass Action Capsule (`26, 266, 316, 34`)
        let cta = RectF::new(26.0, 266.0, MAIN_W - 52.0, 34.0);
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
            [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: lerp_col(col(34, 178, 92, 0.88), col(58, 215, 118, 0.96), hov),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: lerp_col(col(18, 138, 86, 0.92), col(32, 165, 105, 0.98), hov),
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
        p.stroke_solid_round(cta, 17.0, col(255, 255, 255, 0.42 + hov * 0.2), 1.0);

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
            p.icon_equalizer(cta.x + 74.0, cta.cy(), 13.0, TXT_PRIMARY, phase, true);
            p.text(
                "Disconnect AirPods",
                RectF::new(cta.x + 18.0, cta.y, cta.w - 18.0, cta.h),
                TextStyle::BodySemibold,
                TXT_PRIMARY,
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

        // 2. 2-Column Control Center Bento Tiles (`Ear Detection` & `Case Sheet`)
        self.render_bento_tile(
            p,
            RectF::new(14.0, 326.0, 166.0, 86.0),
            "Ear Detection",
            if self.bento_ear.target > 0.5 {
                "Auto-Pause On"
            } else {
                "Off"
            },
            self.bento_ear.pos,
            IOS_GREEN,
            true,
        );

        self.render_bento_tile(
            p,
            RectF::new(188.0, 326.0, 166.0, 86.0),
            "Case Sheet",
            if self.bento_popup.target > 0.5 {
                "iOS Continuity"
            } else {
                "Off"
            },
            self.bento_popup.pos,
            IOS_BLUE,
            false,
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
        accent: D2D1_COLOR_F,
        is_ear_icon: bool,
    ) {
        let on_t = anim_on.clamp(0.0, 1.0);
        let hov = self
            .mouse
            .map(|(x, y)| if r.contains(x, y) { 1.0 } else { 0.0 })
            .unwrap_or(0.0);

        let tint = if on_t > 0.05 {
            Some(D2D1_COLOR_F {
                a: 0.24 * on_t,
                ..accent
            })
        } else {
            None
        };
        p.draw_liquid_card(r, 18.0, self.mouse, hov, tint);

        // Glowing Circular SF Icon Badge
        let ic_cx = r.x + 28.0;
        let ic_cy = r.cy();
        let badge_col = lerp_col(col(255, 255, 255, 0.10), accent, on_t);
        if on_t > 0.2 {
            p.fill_radial_glow(
                ic_cx,
                ic_cy,
                22.0,
                22.0,
                D2D1_COLOR_F {
                    a: 0.35 * on_t,
                    ..accent
                },
            );
        }
        p.fill_circle(ic_cx, ic_cy, 15.5, badge_col);
        p.stroke_circle(ic_cx, ic_cy, 15.5, col(255, 255, 255, 0.28), 0.9);

        let glyph_col = if on_t > 0.4 {
            TXT_PRIMARY
        } else {
            TXT_SECONDARY
        };
        if is_ear_icon {
            p.icon_ear(ic_cx, ic_cy, 9.5, glyph_col);
        } else {
            p.icon_sparkle(ic_cx, ic_cy, 7.6, glyph_col);
        }

        p.text(
            title,
            RectF::new(r.x + 50.0, r.y + 21.0, r.w - 56.0, 18.0),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            true,
        );
        p.text(
            sub,
            RectF::new(r.x + 50.0, r.y + 40.0, r.w - 56.0, 16.0),
            TextStyle::CaptionMuted,
            if on_t > 0.5 { TXT_PRIMARY } else { TXT_MUTED },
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
    ) {
        let cx = r.cx();
        let cy = r.y + 23.0;
        let rad = 19.5;

        // Frosted ring track
        p.stroke_circle(cx, cy, rad, col(255, 255, 255, 0.11), 3.8);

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

            p.draw_gradient_arc(cx, cy, rad, anim_frac.max(0.03), 3.8, c0, c1);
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

        // Label + Vector Bolt / In-Ear status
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
        // 1. AirPods Volume + Mute/Unmute Liquid Glass Card (`14, 98, 340, 66`)
        let vol_card = RectF::new(14.0, 98.0, MAIN_W - 28.0, 66.0);
        p.draw_liquid_card(vol_card, 18.0, self.mouse, 0.0, None);

        // Volume, playback and mute act on the AirPods, so they're inactive until connected.
        let enabled = state.connected_audio;
        let vol_pct = (state.airpods_volume * 100.0).round() as u8;
        let (header, header_col) = if !enabled {
            ("Volume • Not connected".to_string(), TXT_MUTED)
        } else if state.airpods_muted {
            (format!("Volume • {vol_pct}%"), TXT_MUTED)
        } else {
            (format!("Volume • {vol_pct}%"), TXT_PRIMARY)
        };
        p.text(
            &header,
            RectF::new(28.0, 108.0, 180.0, 22.0),
            TextStyle::CardHeader,
            header_col,
            AlignH::Left,
            false,
        );

        // A pill button: (label, accent when "on"). Inactive pills are drawn flat and dim.
        let pill = |r: RectF, label: &str, on: Option<D2D1_COLOR_F>| {
            if !enabled {
                p.fill_solid_round(r, 12.0, col(255, 255, 255, 0.04));
                p.stroke_solid_round(r, 12.0, col(255, 255, 255, 0.10), 0.9);
                p.text(
                    label,
                    r,
                    TextStyle::CaptionMedium,
                    TXT_MUTED,
                    AlignH::Center,
                    false,
                );
                return;
            }
            let hov = self.mouse.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
            let (fill, stroke, text) = match on {
                Some(c) => (
                    D2D1_COLOR_F {
                        a: if hov { 0.32 } else { 0.22 },
                        ..c
                    },
                    c,
                    c,
                ),
                None => (
                    col(255, 255, 255, if hov { 0.16 } else { 0.08 }),
                    col(255, 255, 255, 0.20),
                    TXT_PRIMARY,
                ),
            };
            p.fill_solid_round(r, 12.0, fill);
            p.stroke_solid_round(r, 12.0, stroke, 0.9);
            p.text(
                label,
                r,
                TextStyle::CaptionMedium,
                text,
                AlignH::Center,
                false,
            );
        };
        pill(
            RectF::new(MAIN_W - 164.0, 108.0, 62.0, 24.0),
            if enabled && state.media_playing {
                "Pause"
            } else {
                "Play"
            },
            (state.media_playing).then_some(IOS_GREEN),
        );
        pill(
            RectF::new(MAIN_W - 96.0, 108.0, 70.0, 24.0),
            if enabled && state.airpods_muted {
                "Unmute"
            } else {
                "Mute"
            },
            (state.airpods_muted).then_some(IOS_CORAL),
        );

        let vol_r = Self::slider_volume_rect();
        if enabled {
            self.render_capsule_slider(
                p,
                vol_r,
                if state.airpods_muted {
                    0.0
                } else {
                    state.airpods_volume
                },
                if state.airpods_muted {
                    TXT_MUTED
                } else {
                    IOS_BLUE
                },
            );
        } else {
            // Bare track, no level or knob.
            let track = RectF::new(vol_r.x, vol_r.cy() - 4.0, vol_r.w, 8.0);
            p.fill_solid_round(track, 4.0, col(8, 10, 18, 0.40));
            p.stroke_solid_round(track, 4.0, col(255, 255, 255, 0.08), 0.8);
        }

        // 2. AirPlay & Speakers Card (`14, 172, 340, 262`)
        let card = RectF::new(14.0, 172.0, MAIN_W - 28.0, 262.0);
        p.draw_liquid_card(card, 20.0, self.mouse, 0.0, None);

        p.text(
            "AirPlay & Speakers",
            RectF::new(28.0, 182.0, 190.0, 22.0),
            TextStyle::CardHeader,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );

        let btn_ref = RectF::new(MAIN_W - 96.0, 182.0, 70.0, 24.0);
        let ref_hov = self
            .mouse
            .map(|(x, y)| btn_ref.contains(x, y))
            .unwrap_or(false);
        p.fill_solid_round(
            btn_ref,
            12.0,
            col(255, 255, 255, if ref_hov { 0.16 } else { 0.08 }),
        );
        p.stroke_solid_round(btn_ref, 12.0, col(255, 255, 255, 0.20), 0.9);
        p.icon_refresh(btn_ref.x + 14.0, btn_ref.cy(), 5.2, TXT_PRIMARY);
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
            for (i, ep) in endpoints.iter().take(4).enumerate() {
                let row = RectF::new(24.0, 218.0 + (i as f32) * 52.0, MAIN_W - 48.0, 45.0);
                let hov = self.mouse.map(|(x, y)| row.contains(x, y)).unwrap_or(false);

                let bg = if ep.is_default {
                    col(10, 132, 255, 0.24)
                } else if hov {
                    col(255, 255, 255, 0.11)
                } else {
                    col(255, 255, 255, 0.055)
                };
                p.fill_solid_round(row, 14.0, bg);
                p.stroke_solid_round(
                    row,
                    14.0,
                    if ep.is_default {
                        IOS_BLUE_LIGHT
                    } else {
                        col(255, 255, 255, 0.13)
                    },
                    1.0,
                );

                // Device Icon Circle
                let ic_x = row.x + 23.0;
                let ic_y = row.cy();
                p.fill_circle(
                    ic_x,
                    ic_y,
                    13.5,
                    if ep.is_default {
                        IOS_BLUE
                    } else {
                        col(255, 255, 255, 0.10)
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

        // Bottom Proximity Telemetry Card
        let tele = RectF::new(14.0, 436.0, MAIN_W - 28.0, 54.0);
        p.draw_liquid_card(tele, 16.0, self.mouse, 0.0, None);
        p.text(
            "Bluetooth LE Proximity Telemetry",
            RectF::new(tele.x + 14.0, tele.y + 9.0, 210.0, 18.0),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );
        let sig_txt = if state.rssi > -100 {
            format!(
                "Live Signal: {} dBm  •  Zero-Driver Passive Mode",
                state.rssi
            )
        } else {
            "Waiting for AirPods Continuity broadcast…".to_string()
        };
        p.text(
            &sig_txt,
            RectF::new(tele.x + 14.0, tele.y + 28.0, 265.0, 16.0),
            TextStyle::CaptionMuted,
            TXT_SECONDARY,
            AlignH::Left,
            false,
        );
        p.icon_signal_bars(
            tele.right() - 16.0,
            tele.cy(),
            state.rssi,
            IOS_GREEN,
            col(255, 255, 255, 0.16),
        );
    }

    // ========================================================================
    // Tab 3: Bespoke iOS Settings, Capsule Track Sliders & Zero-Driver Bridge
    // ========================================================================

    fn render_settings_tab(&self, p: &D2DPainter, _state: &AirPodsState, cfg: &AppConfig) {
        // Card 1: General & Playback Toggles (`14, 96, 340, 166`)
        let card1 = RectF::new(14.0, 96.0, MAIN_W - 28.0, 166.0);
        p.draw_liquid_card(card1, 20.0, self.mouse, 0.0, None);

        self.render_ios_switch_row(
            p,
            RectF::new(26.0, 100.0, MAIN_W - 52.0, 40.0),
            "Launch at Login",
            "Start quietly in tray with Windows",
            self.sw_startup.pos,
        );
        p.line(
            26.0,
            140.0,
            MAIN_W - 26.0,
            140.0,
            col(255, 255, 255, 0.09),
            1.0,
        );

        self.render_ios_switch_row(
            p,
            RectF::new(26.0, 140.0, MAIN_W - 52.0, 40.0),
            "Auto-Route Audio",
            "Switch PC speakers & AirPods on ear",
            self.sw_autoroute.pos,
        );
        p.line(
            26.0,
            180.0,
            MAIN_W - 26.0,
            180.0,
            col(255, 255, 255, 0.09),
            1.0,
        );

        self.render_ios_switch_row(
            p,
            RectF::new(26.0, 180.0, MAIN_W - 52.0, 40.0),
            "Single AirPod Mode",
            "Only pause when both buds are out",
            if cfg.single_airpod_mode { 1.0 } else { 0.0 },
        );
        p.line(
            26.0,
            220.0,
            MAIN_W - 26.0,
            220.0,
            col(255, 255, 255, 0.09),
            1.0,
        );

        self.render_ios_switch_row(
            p,
            RectF::new(26.0, 220.0, MAIN_W - 52.0, 40.0),
            "Stay Paused if Manual",
            "Never auto-resume manually paused media",
            if cfg.stay_paused_if_manual { 1.0 } else { 0.0 },
        );

        // Card 2: Alerts & Precision Tuning (`14, 268, 340, 168`)
        let card2 = RectF::new(14.0, 268.0, MAIN_W - 28.0, 168.0);
        p.draw_liquid_card(card2, 20.0, self.mouse, 0.0, None);

        self.render_ios_switch_row(
            p,
            RectF::new(26.0, 272.0, MAIN_W - 52.0, 40.0),
            "Low Battery Alerts",
            "Native Windows toast notification",
            self.sw_lowbat.pos,
        );
        p.line(
            26.0,
            312.0,
            MAIN_W - 26.0,
            312.0,
            col(255, 255, 255, 0.09),
            1.0,
        );

        // Slider 1: Low Battery Threshold (`label y=314, track y=335`)
        p.text(
            "Low Battery Alert Threshold",
            RectF::new(26.0, 314.0, 210.0, 18.0),
            TextStyle::CaptionMedium,
            TXT_SECONDARY,
            AlignH::Left,
            false,
        );
        p.text(
            &format!("{}%", cfg.low_battery_threshold),
            RectF::new(MAIN_W - 86.0, 314.0, 60.0, 18.0),
            TextStyle::BodySemibold,
            IOS_CYAN,
            AlignH::Right,
            false,
        );
        let bat_norm = ((cfg.low_battery_threshold as f32 - 5.0) / 35.0).clamp(0.0, 1.0);
        self.render_capsule_slider(p, Self::slider_low_bat_rect(), bat_norm, IOS_BLUE);

        // Slider 2: Remove-to-Pause Delay (`label y=352, track y=373`)
        p.text(
            "Remove-to-Pause Delay",
            RectF::new(26.0, 352.0, 210.0, 18.0),
            TextStyle::CaptionMedium,
            TXT_SECONDARY,
            AlignH::Left,
            false,
        );
        let delay_txt = if cfg.remove_to_pause_delay_ms == 0 {
            "Instant".to_string()
        } else {
            format!("{:.1}s", cfg.remove_to_pause_delay_ms as f32 / 1000.0)
        };
        p.text(
            &delay_txt,
            RectF::new(MAIN_W - 96.0, 352.0, 70.0, 18.0),
            TextStyle::BodySemibold,
            IOS_CYAN,
            AlignH::Right,
            false,
        );
        let delay_norm = (cfg.remove_to_pause_delay_ms as f32 / 3000.0).clamp(0.0, 1.0);
        self.render_capsule_slider(p, Self::slider_pause_delay_rect(), delay_norm, IOS_AMBER);

        // Slider 3: Proximity Signal Cutoff (`label y=390, track y=411`)
        p.text(
            "Proximity Signal Cutoff",
            RectF::new(26.0, 390.0, 210.0, 18.0),
            TextStyle::CaptionMedium,
            TXT_SECONDARY,
            AlignH::Left,
            false,
        );
        p.text(
            &format!("{} dBm", cfg.min_rssi_dbm),
            RectF::new(MAIN_W - 96.0, 390.0, 70.0, 18.0),
            TextStyle::BodySemibold,
            IOS_CYAN,
            AlignH::Right,
            false,
        );
        let rssi_norm = ((cfg.min_rssi_dbm as f32 + 95.0) / 50.0).clamp(0.0, 1.0);
        self.render_capsule_slider(p, Self::slider_rssi_rect(), rssi_norm, IOS_GREEN);

        // Card 3: Updates (`14, 444, 340, 44`)
        let card3 = RectF::new(14.0, 444.0, MAIN_W - 28.0, 44.0);
        p.draw_liquid_card(card3, 20.0, self.mouse, 0.0, None);
        let current = crate::updater::CURRENT_VERSION;
        let status = self.shown_update_status();
        let (status_txt, status_col) = match status {
            UpdateUiStatus::Idle => (format!("Version {current}"), TXT_SECONDARY),
            UpdateUiStatus::Checking => ("Checking for updates...".to_string(), TXT_SECONDARY),
            UpdateUiStatus::UpToDate if self.update_user_checked => (
                format!("Up to date ({current})  •  just checked"),
                IOS_GREEN,
            ),
            UpdateUiStatus::UpToDate => {
                (format!("Version {current}  •  Up to date"), TXT_SECONDARY)
            }
            UpdateUiStatus::Available(tag) => {
                (format!("{tag} available  •  you have {current}"), IOS_GREEN)
            }
            UpdateUiStatus::Failed => ("Couldn't check, try again".to_string(), IOS_ORANGE),
        };
        p.text(
            "Updates",
            RectF::new(26.0, 447.0, 200.0, 18.0),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );
        if let Some(short) = crate::updater::build_commit_short() {
            let link = Self::commit_link_rect();
            let l_hov = self
                .mouse
                .map(|(x, y)| link.contains(x, y))
                .unwrap_or(false);
            p.text(
                &format!("build {short}"),
                link,
                TextStyle::CaptionMedium,
                if l_hov { IOS_CYAN } else { IOS_BLUE_LIGHT },
                AlignH::Left,
                false,
            );
        }
        p.text(
            &status_txt,
            RectF::new(26.0, 465.0, MAIN_W - 52.0 - 104.0, 16.0),
            TextStyle::CaptionMuted,
            status_col,
            AlignH::Left,
            false,
        );
        let btn = Self::update_button_rect();
        let b_hov = self.mouse.map(|(x, y)| btn.contains(x, y)).unwrap_or(false);
        let (btn_txt, accent) = match status {
            UpdateUiStatus::Checking => ("Checking", TXT_MUTED),
            UpdateUiStatus::Available(_) => ("Install", IOS_GREEN),
            _ => ("Check Now", IOS_BLUE_LIGHT),
        };
        p.fill_solid_round(
            btn,
            14.0,
            col(255, 255, 255, if b_hov { 0.18 } else { 0.09 }),
        );
        p.stroke_solid_round(btn, 14.0, col(255, 255, 255, 0.24), 1.0);
        p.text(
            btn_txt,
            btn,
            TextStyle::CaptionMedium,
            accent,
            AlignH::Center,
            false,
        );

        // Clean Footer Bar (`y = 492..528`)
        p.text(
            "Ctrl+Alt+A  Window   •   Ctrl+Alt+C  Audio",
            RectF::new(18.0, 498.0, 255.0, 24.0),
            TextStyle::CaptionMuted,
            TXT_SECONDARY,
            AlignH::Left,
            false,
        );

        let quit_r = RectF::new(MAIN_W - 82.0, 496.0, 68.0, 28.0);
        let q_hov = self
            .mouse
            .map(|(x, y)| quit_r.contains(x, y))
            .unwrap_or(false);
        p.fill_solid_round(
            quit_r,
            14.0,
            col(255, 69, 58, if q_hov { 0.34 } else { 0.16 }),
        );
        p.stroke_solid_round(quit_r, 14.0, col(255, 69, 58, 0.55), 1.0);
        p.text(
            "Quit",
            quit_r,
            TextStyle::CaptionMedium,
            IOS_CORAL,
            AlignH::Center,
            false,
        );
    }

    fn render_ios_switch_row(
        &self,
        p: &D2DPainter,
        r: RectF,
        title: &str,
        sub: &str,
        anim_val: f32,
    ) {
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
        p.stroke_solid_round(sw, 11.5, col(255, 255, 255, 0.24), 0.9);

        let knob_x = sw.x + 11.5 + t * (sw.w - 23.0);
        p.fill_circle(knob_x, sw.cy() + 1.0, 9.2, col(0, 0, 0, 0.28));
        p.fill_circle(knob_x, sw.cy(), 9.2, col(255, 255, 255, 1.0));
    }

    fn render_capsule_slider(&self, p: &D2DPainter, r: RectF, norm: f32, accent: D2D1_COLOR_F) {
        let track_h = 8.0;
        let track = RectF::new(r.x, r.cy() - track_h * 0.5, r.w, track_h);
        p.fill_solid_round(track, 4.0, col(8, 10, 18, 0.55));
        p.stroke_solid_round(track, 4.0, col(255, 255, 255, 0.12), 0.8);

        let fill_w = (track.w * norm).max(8.0);
        let fill = RectF::new(track.x, track.y, fill_w, track.h);
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: accent,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: IOS_CYAN,
            },
        ];
        p.fill_linear_round(
            fill,
            4.0,
            pt(fill.x, fill.y),
            pt(fill.right(), fill.y),
            &stops,
        );

        // Floating glass thumb
        let kx = track.x + 4.0 + norm * (track.w - 8.0);
        p.fill_circle(kx, track.cy() + 1.2, 7.6, col(0, 0, 0, 0.35));
        p.fill_circle(kx, track.cy(), 7.4, col(255, 255, 255, 1.0));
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

    pub fn render_case_popup(
        &self,
        p: &D2DPainter,
        state: &AirPodsState,
        elapsed: f32,
        duration: f32,
        mouse: Option<(f32, f32)>,
    ) {
        p.clear_transparent();

        // Flush edge-to-edge with Windows 11 DWM rounded corners (8px radius — zero double corners!)
        let card = RectF::new(0.0, 0.0, POPUP_W, POPUP_H);
        p.fill_solid_round(card, 8.0, col(14, 17, 26, 0.78));
        p.draw_liquid_card(card, 8.0, mouse, 0.08, None);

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
        p.fill_solid_round(
            close_r,
            12.0,
            col(255, 255, 255, if cl_hov { 0.22 } else { 0.10 }),
        );
        p.icon_close(close_r.cx(), close_r.cy(), 5.0, TXT_SECONDARY);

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
        );
        self.render_radial_battery(
            p,
            RectF::new(card.x + 10.0 + cw, card.y + 154.0, cw, 64.0),
            "Case",
            state.case_battery,
            (state.case_battery.unwrap_or(0) as f32 / 100.0) * ease,
            state.case_charging,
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
        );

        // Liquid Shimmer Auto-Dismiss Filament at Bottom
        let rem = (1.0 - elapsed / duration).clamp(0.0, 1.0);
        let fil_w = (card.w - 90.0) * rem;
        if fil_w > 4.0 {
            let fil = RectF::new(card.cx() - fil_w * 0.5, card.bottom() - 8.0, fil_w, 2.6);
            p.fill_solid_round(fil, 1.3, col(100, 210, 255, 0.55));
        }
    }
}
