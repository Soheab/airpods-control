//! "Settings" tab: titled sections of rows that scroll with the mouse wheel.

use super::widgets::*;
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Toggle {
    LaunchAtLogin,
    KeepOnTop,
    HomeAnimations,
    AutoRoute,
    UnmuteOnStart,
    SinglePod,
    StayPaused,
    LowBattery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    GlassStyle,
    GlassQuality,
    Slider(DragSlider),
    Toggle(Toggle),
    Shortcut(KeybindSlot),
    Signal,
    Updates,
}

impl Toggle {
    fn value(self, cfg: &mut AppConfig) -> &mut bool {
        match self {
            Toggle::LaunchAtLogin => &mut cfg.run_on_startup,
            Toggle::KeepOnTop => &mut cfg.keep_on_top,
            Toggle::HomeAnimations => &mut cfg.home_animations,
            Toggle::AutoRoute => &mut cfg.auto_switch_audio_output,
            Toggle::UnmuteOnStart => &mut cfg.auto_unmute_on_start,
            Toggle::SinglePod => &mut cfg.single_airpod_mode,
            Toggle::StayPaused => &mut cfg.stay_paused_if_manual,
            Toggle::LowBattery => &mut cfg.low_battery_notifications,
        }
    }

    pub(super) fn flip(self, cfg: &mut AppConfig) {
        let value = self.value(cfg);
        *value = !*value;
    }
}

impl Item {
    fn height(&self) -> f32 {
        match self {
            Item::GlassStyle | Item::GlassQuality => SEGMENT_ROW_H,
            Item::Slider(_) => SLIDER_ROW_H,
            Item::Toggle(_) => SWITCH_ROW_H,
            Item::Shortcut(_) | Item::Signal => 36.0,
            Item::Updates => 44.0,
        }
    }
}

fn sections(state: &AirPodsState) -> Vec<(&'static str, Vec<Item>)> {
    let mut shortcuts = vec![
        Item::Shortcut(KeybindSlot::ToggleUi),
        Item::Shortcut(KeybindSlot::ConnectAudio),
    ];
    // The ANC shortcut does nothing without noise control, so don't offer it.
    if controls::anc_available(state) {
        shortcuts.push(Item::Shortcut(KeybindSlot::CycleAnc));
    }
    vec![
        (
            "Appearance",
            vec![
                Item::GlassStyle,
                Item::Slider(DragSlider::GlassTransparency),
                Item::Slider(DragSlider::GlassBlur),
                Item::Slider(DragSlider::GlassDistortion),
                Item::GlassQuality,
                Item::Toggle(Toggle::HomeAnimations),
            ],
        ),
        (
            "General",
            vec![
                Item::Toggle(Toggle::LaunchAtLogin),
                Item::Toggle(Toggle::KeepOnTop),
            ],
        ),
        (
            "Ear Detection",
            vec![
                Item::Toggle(Toggle::SinglePod),
                Item::Toggle(Toggle::StayPaused),
                Item::Slider(DragSlider::RemoveToPauseDelay),
                Item::Slider(DragSlider::MinRssi),
                Item::Signal,
            ],
        ),
        (
            "Battery",
            vec![
                Item::Toggle(Toggle::LowBattery),
                Item::Slider(DragSlider::LowBattery),
            ],
        ),
        ("Shortcuts", shortcuts),
        ("About", vec![Item::Updates]),
    ]
}

fn layout(state: &AirPodsState, scroll: f32) -> Page<Item> {
    Page::new(sections(state), Item::height, scroll)
}

fn keycap(row: RectF) -> RectF {
    RectF::new(row.right() - 124.0, row.cy() - 13.0, 124.0, 26.0)
}

fn update_button(row: RectF) -> RectF {
    RectF::new(row.right() - 96.0, row.cy() - 14.0, 96.0, 28.0)
}

fn commit_link(row: RectF) -> RectF {
    RectF::new(row.x + 62.0, row.y + 4.0, 96.0, 18.0)
}

fn shortcut_text(slot: KeybindSlot, cfg: &AppConfig) -> (&'static str, Keybind) {
    match slot {
        KeybindSlot::ToggleUi => ("Show or Hide Window", cfg.hotkey_toggle_ui),
        KeybindSlot::ConnectAudio => ("Switch Audio Output", cfg.hotkey_connect_audio),
        KeybindSlot::CycleAnc => ("Cycle Noise Control", cfg.hotkey_cycle_anc),
    }
}

impl LiquidUiState {
    /// Horizontal extent of every slider in Settings (used to map a drag to a value).
    pub(super) fn settings_track() -> RectF {
        RectF::new(ROW_X, 0.0, ROW_W, 14.0)
    }

    pub(super) fn scroll_settings(&mut self, notches: f32, state: &AirPodsState) {
        scroll_by(
            &self.settings_scroll,
            notches,
            layout(state, 0.0).max_scroll,
        );
    }

    pub(super) fn settings_on_left_down(
        &mut self,
        mx: f32,
        my: f32,
        state: &AirPodsState,
        cfg: &mut AppConfig,
        actions: &mut Vec<UiAction>,
    ) {
        let Some((item, row)) = layout(state, self.settings_scroll.get()).at(mx, my) else {
            return;
        };
        match item {
            Item::GlassStyle => {
                let Some(i) = segment_at(segment_bar(row), mx, my, 4) else {
                    return;
                };
                let next = GlassStyle::from_index(i);
                if cfg.glass_style != next {
                    cfg.glass_style = next;
                    actions.push(UiAction::SaveConfig);
                }
            }
            Item::GlassQuality => {
                let Some(i) = segment_at(segment_bar(row), mx, my, 3) else {
                    return;
                };
                let next = GlassQuality::from_index(i);
                if cfg.glass_quality != next {
                    cfg.glass_quality = next;
                    actions.push(UiAction::SaveConfig);
                }
            }
            Item::Slider(slider) => {
                if slider_track(row).inset(-6.0).contains(mx, my) {
                    self.dragging_slider = Some(slider);
                    self.apply_slider_drag(slider, mx, cfg, actions);
                }
            }
            Item::Toggle(toggle) => {
                toggle.flip(cfg);
                actions.push(UiAction::SaveConfig);
            }
            Item::Shortcut(slot) => {
                self.listening_keybind = if self.listening_keybind == Some(slot) {
                    None
                } else {
                    Some(slot)
                };
            }
            Item::Updates => {
                if crate::updater::BUILD_COMMIT.is_some() && commit_link(row).contains(mx, my) {
                    actions.push(UiAction::OpenBuildCommit);
                } else if update_button(row).inset(-4.0).contains(mx, my) {
                    match self.shown_update_status() {
                        UpdateUiStatus::Checking => {}
                        UpdateUiStatus::Available(_) => actions.push(UiAction::InstallUpdate),
                        _ => actions.push(UiAction::CheckForUpdates),
                    }
                }
            }
            Item::Signal => {}
        }
    }

    pub(super) fn render_settings_tab(
        &self,
        p: &D2DPainter,
        state: &AirPodsState,
        cfg: &AppConfig,
    ) {
        let max = layout(state, 0.0).max_scroll;
        let scroll = self.settings_scroll.get().clamp(0.0, max);
        self.settings_scroll.set(scroll);
        // Hairlines between two switches or two shortcuts
        let divided = |a: &Item, b: &Item| {
            matches!(
                (a, b),
                (Item::Toggle(_), Item::Toggle(_)) | (Item::Shortcut(_), Item::Shortcut(_))
            )
        };
        self.render_page(p, &layout(state, scroll), scroll, divided, |item, row| {
            self.render_settings_item(p, state, cfg, *item, row)
        });
    }

    pub(super) fn settings_hover_text(
        &self,
        mx: f32,
        my: f32,
        state: &AirPodsState,
    ) -> Option<(RectF, &'static str)> {
        let (item, row) = layout(state, self.settings_scroll.get()).at(mx, my)?;
        let within = |r: RectF, text| r.contains(mx, my).then_some((r, text));
        match item {
            Item::GlassQuality => {
                let bar = segment_bar(row);
                let i = segment_at(bar, mx, my, 3)?;
                let w = bar.w / 3.0;
                Some((
                    RectF::new(bar.x + i as f32 * w, bar.y, w, bar.h),
                    [
                        "Windows blur, lightest on your PC",
                        "Glass that updates when needed",
                        "Live glass, uses the most power",
                    ][i],
                ))
            }
            Item::Slider(slider) => {
                let text = match slider {
                    DragSlider::RemoveToPauseDelay => "Wait this long before pausing",
                    DragSlider::MinRssi => "Ignore AirPods with a weaker signal",
                    DragSlider::GlassDistortion => "How much the edges bend the background",
                    _ => return None,
                };
                Some((row, text))
            }
            Item::Shortcut(slot) => within(
                keycap(row),
                if self.listening_keybind == Some(slot) {
                    "Esc cancels, Backspace clears"
                } else {
                    "Click to change"
                },
            ),
            Item::Updates if crate::updater::BUILD_COMMIT.is_some() => {
                within(commit_link(row), "Open this commit on GitHub")
            }
            _ => None,
        }
    }

    fn render_settings_item(
        &self,
        p: &D2DPainter,
        state: &AirPodsState,
        cfg: &AppConfig,
        item: Item,
        row: RectF,
    ) {
        match item {
            Item::GlassStyle => self.render_segments(
                p,
                row,
                "Style",
                &["Clear", "Frosted", "Tinted", "Acrylic"],
                cfg.glass_style.as_index(),
                self.glass_style_pill.pos,
            ),
            Item::GlassQuality => {
                let i = cfg.glass_quality.as_index();
                self.render_segments(
                    p,
                    row,
                    "Performance",
                    &["Eco", "Balanced", "Ultra"],
                    i,
                    i as f32,
                )
            }
            Item::Slider(slider) => self.render_settings_slider(p, cfg, slider, row),
            Item::Toggle(toggle) => self.render_toggle(p, toggle, row),
            Item::Shortcut(slot) => self.render_shortcut(p, cfg, slot, row),
            Item::Updates => self.render_updates(p, row),
            Item::Signal => self.render_signal(p, state, row),
        }
    }

    pub(super) fn render_toggle(&self, p: &D2DPainter, toggle: Toggle, row: RectF) {
        let (title, sub, pos) = match toggle {
            Toggle::LaunchAtLogin => (
                "Launch at Login",
                "Start quietly in the tray",
                self.sw_startup.pos,
            ),
            Toggle::KeepOnTop => (
                "Keep on Top",
                "Pin the window above other apps",
                self.sw_keep_on_top.pos,
            ),
            Toggle::HomeAnimations => (
                "Home Animations",
                "Move the waves and AirPods",
                self.sw_home_anim.pos,
            ),
            Toggle::AutoRoute => (
                "Auto-Route Audio",
                "Switch between speakers and AirPods",
                self.sw_autoroute.pos,
            ),
            Toggle::UnmuteOnStart => (
                "Unmute on Start",
                "Unmute the AirPods at launch",
                self.sw_unmute_start.pos,
            ),
            Toggle::SinglePod => (
                "Single AirPod Mode",
                "Only pause when both are out",
                self.sw_single_pod.pos,
            ),
            Toggle::StayPaused => (
                "Stay Paused if Manual",
                "Don't resume media you paused",
                self.sw_stay_paused.pos,
            ),
            Toggle::LowBattery => (
                "Low Battery Alerts",
                "Show a Windows notification",
                self.sw_lowbat.pos,
            ),
        };
        self.render_ios_switch_row(p, row, title, sub, pos);
    }

    /// Live signal strength, to compare with the minimum above it.
    fn render_signal(&self, p: &D2DPainter, state: &AirPodsState, row: RectF) {
        let heard = state.rssi > -100;
        p.text(
            "Current Signal",
            RectF::new(row.x, row.y, 150.0, row.h),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );
        let value = if heard {
            format!("{} dBm", state.rssi)
        } else {
            "No AirPods nearby".to_string()
        };
        p.text(
            &value,
            RectF::new(row.right() - 146.0, row.y, 120.0, row.h),
            TextStyle::CaptionMedium,
            if heard { IOS_CYAN } else { TXT_SECONDARY },
            AlignH::Right,
            false,
        );
        p.icon_signal_bars(
            row.right(),
            row.cy(),
            state.rssi,
            if heard { IOS_GREEN } else { TXT_MUTED },
            col(255, 255, 255, 0.16),
        );
    }

    fn render_settings_slider(
        &self,
        p: &D2DPainter,
        cfg: &AppConfig,
        slider: DragSlider,
        row: RectF,
    ) {
        let percent = |v: f32| format!("{}%", (v * 100.0).round() as i32);
        let (label, value, norm) = match slider {
            DragSlider::GlassTransparency => (
                "Transparency",
                percent(cfg.glass_transparency),
                cfg.glass_transparency,
            ),
            DragSlider::GlassBlur => ("Blur", percent(cfg.glass_blur), cfg.glass_blur),
            DragSlider::GlassDistortion => (
                "Edge Distortion",
                percent(cfg.glass_distortion),
                cfg.glass_distortion,
            ),
            DragSlider::LowBattery => (
                "Alert Below",
                format!("{}%", cfg.low_battery_threshold),
                (cfg.low_battery_threshold as f32 - 5.0) / 35.0,
            ),
            DragSlider::RemoveToPauseDelay => (
                "Pause Delay",
                if cfg.remove_to_pause_delay_ms == 0 {
                    "Instant".to_string()
                } else {
                    format!("{:.1}s", cfg.remove_to_pause_delay_ms as f32 / 1000.0)
                },
                cfg.remove_to_pause_delay_ms as f32 / 3000.0,
            ),
            DragSlider::MinRssi => (
                "Minimum Signal",
                format!("{} dBm", cfg.min_rssi_dbm),
                (cfg.min_rssi_dbm as f32 + 95.0) / 50.0,
            ),
            // These sliders live on other tabs.
            DragSlider::OverviewVolume | DragSlider::MediaSeek | DragSlider::AdaptiveLevel => {
                return
            }
        };
        self.render_row_label(p, row, label, Some(&value));
        self.render_capsule_slider(
            p,
            slider_track(row),
            norm,
            IOS_BLUE,
            self.dragging_slider == Some(slider),
        );
    }

    fn render_shortcut(&self, p: &D2DPainter, cfg: &AppConfig, slot: KeybindSlot, row: RectF) {
        let (label, bind) = shortcut_text(slot, cfg);
        let listening = self.listening_keybind == Some(slot);
        let hov = self.hovers(row);
        p.text(
            label,
            RectF::new(row.x, row.y, row.w - 132.0, row.h),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );
        let cap = keycap(row);
        let (fill, stroke) = if listening {
            (col(100, 210, 255, 0.24), IOS_CYAN)
        } else if hov {
            (col(255, 255, 255, 0.15), col(255, 255, 255, 0.32))
        } else {
            (col(255, 255, 255, 0.08), col(255, 255, 255, 0.16))
        };
        p.fill_solid_round(cap, 13.0, fill);
        p.stroke_solid_round(cap, 13.0, stroke, 0.9);
        let text = if listening {
            "Press keys…".to_string()
        } else {
            bind.label()
        };
        p.text(
            &text,
            cap,
            TextStyle::CaptionMedium,
            if listening { IOS_CYAN } else { TXT_PRIMARY },
            AlignH::Center,
            true,
        );
    }

    fn render_updates(&self, p: &D2DPainter, row: RectF) {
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
            RectF::new(row.x, row.y + 4.0, 62.0, 18.0),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );
        if let Some(short) = crate::updater::build_commit_short() {
            let link = commit_link(row);
            p.text(
                &format!("build {short}"),
                link,
                TextStyle::CaptionMedium,
                if self.hovers(link) {
                    IOS_CYAN
                } else {
                    IOS_BLUE_LIGHT
                },
                AlignH::Left,
                false,
            );
        }
        p.text(
            &status_txt,
            RectF::new(row.x, row.y + 23.0, row.w - 104.0, 16.0),
            TextStyle::CaptionMuted,
            status_col,
            AlignH::Left,
            true,
        );
        let btn = update_button(row);
        let (btn_txt, accent) = match status {
            UpdateUiStatus::Checking => ("Checking", TXT_MUTED),
            UpdateUiStatus::Available(_) => ("Install", IOS_GREEN),
            _ => ("Check Now", TXT_PRIMARY),
        };
        p.fill_solid_round(
            btn,
            14.0,
            col(255, 255, 255, if self.hovers(btn) { 0.18 } else { 0.09 }),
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_of(state: &AirPodsState, scroll: f32, wanted: Item) -> RectF {
        layout(state, scroll)
            .items
            .into_iter()
            .find(|(i, _)| *i == wanted)
            .map(|(_, r)| r)
            .expect("row exists")
    }

    #[test]
    fn rows_do_not_overlap_and_the_last_one_is_reachable() {
        let state = AirPodsState::default();
        let max = layout(&state, 0.0).max_scroll;
        assert!(max > 0.0);
        let placed = layout(&state, max);
        for pair in placed.items.windows(2) {
            assert!(pair[0].1.bottom() <= pair[1].1.y + 0.01);
        }
        let last = placed.items.last().unwrap();
        assert_eq!(last.0, Item::Updates);
        assert!(last.1.bottom() <= VIEW.bottom());
    }

    #[test]
    fn anc_shortcut_only_with_noise_control() {
        let anc = Item::Shortcut(KeybindSlot::CycleAnc);
        let has = |s: &AirPodsState| layout(s, 0.0).items.iter().any(|(i, _)| *i == anc);
        let mut state = AirPodsState {
            model: crate::protocol::AirPodsModel::AirPodsPro2UsbC,
            ..Default::default()
        };
        assert!(!has(&state));
        state.aap_bridge_connected = true;
        assert!(has(&state));
    }

    #[test]
    fn clicks_follow_the_scroll_offset() {
        let state = AirPodsState::default();
        let mut cfg = AppConfig::default();
        let mut ui = LiquidUiState::new(&cfg);
        let mut actions = Vec::new();
        let item = Item::Toggle(Toggle::LowBattery);

        // Below the visible area: not clickable until scrolled into view.
        let row = row_of(&state, 0.0, item);
        assert!(row.y > VIEW.bottom());
        ui.settings_on_left_down(row.cx(), row.cy(), &state, &mut cfg, &mut actions);
        assert!(cfg.low_battery_notifications && actions.is_empty());

        ui.scroll_settings(-8.0, &state);
        let row = row_of(&state, ui.settings_scroll.get(), item);
        ui.settings_on_left_down(row.cx(), row.cy(), &state, &mut cfg, &mut actions);
        assert!(!cfg.low_battery_notifications);
        assert_eq!(actions.len(), 1);

        // Scrolling stops at both ends.
        ui.scroll_settings(-1000.0, &state);
        assert_eq!(ui.settings_scroll.get(), layout(&state, 0.0).max_scroll);
        ui.scroll_settings(1000.0, &state);
        assert_eq!(ui.settings_scroll.get(), 0.0);
    }

    #[test]
    fn wheel_over_the_navbar_switches_tabs() {
        let state = AirPodsState::default();
        let mut ui = LiquidUiState::new(&AppConfig::default());
        let mut actions = Vec::new();
        let (x, y) = (NAVBAR.cx(), NAVBAR.cy());
        let mut wheel = |ui: &mut LiquidUiState, notches| {
            ui.on_mouse_wheel(x, y, notches, &state, &[], &mut actions);
            ui.active_tab
        };
        assert_eq!(wheel(&mut ui, -1.0), ActiveTab::AudioOutput);
        assert_eq!(wheel(&mut ui, -1.0), ActiveTab::Settings);
        assert_eq!(wheel(&mut ui, -1.0), ActiveTab::Settings);
        assert_eq!(ui.settings_scroll.get(), 0.0);
        // Touchpads send fractions of a notch; they add up.
        assert_eq!(wheel(&mut ui, 0.5), ActiveTab::Settings);
        assert_eq!(wheel(&mut ui, 0.5), ActiveTab::AudioOutput);
    }
}
