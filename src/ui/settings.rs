//! "Settings" tab: titled sections of rows that scroll with the mouse wheel.
//!
//! `layout` places every row once, and both drawing and hit-testing use its result, so a row's
//! click area always matches what is on screen.

use super::*;

/// Visible area of the tab (below the segmented tabs).
const VIEW: RectF = RectF {
    x: 14.0,
    y: 97.0,
    w: MAIN_W - 28.0,
    h: MAIN_H - 97.0 - 10.0,
};
const ROW_X: f32 = 28.0;
const ROW_W: f32 = MAIN_W - 56.0;
const TITLE_H: f32 = 30.0;
const CARD_PAD: f32 = 4.0;
const SECTION_GAP: f32 = 6.0;
/// Pixels scrolled per wheel notch.
const WHEEL_STEP: f32 = 56.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Toggle {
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
    Updates,
    Quit,
}

impl Item {
    fn height(self) -> f32 {
        match self {
            Item::GlassStyle | Item::GlassQuality => 55.0,
            Item::Slider(_) => 41.0,
            Item::Toggle(_) => 41.0,
            Item::Shortcut(_) => 36.0,
            Item::Updates => 44.0,
            Item::Quit => 36.0,
        }
    }
}

struct Layout {
    titles: Vec<(&'static str, RectF)>,
    cards: Vec<RectF>,
    items: Vec<(Item, RectF)>,
    max_scroll: f32,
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
                Item::Toggle(Toggle::AutoRoute),
                Item::Toggle(Toggle::UnmuteOnStart),
            ],
        ),
        (
            "Ear Detection",
            vec![
                Item::Toggle(Toggle::SinglePod),
                Item::Toggle(Toggle::StayPaused),
                Item::Slider(DragSlider::RemoveToPauseDelay),
                Item::Slider(DragSlider::MinRssi),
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
        ("", vec![Item::Quit]),
    ]
}

fn layout(state: &AirPodsState, scroll: f32) -> Layout {
    let mut out = Layout {
        titles: Vec::new(),
        cards: Vec::new(),
        items: Vec::new(),
        max_scroll: 0.0,
    };
    let mut y = VIEW.y - scroll;
    for (title, items) in sections(state) {
        if items == [Item::Quit] {
            let r = RectF::new(VIEW.x, y, VIEW.w, Item::Quit.height());
            out.items.push((Item::Quit, r));
            y = r.bottom() + SECTION_GAP;
            continue;
        }
        out.titles
            .push((title, RectF::new(VIEW.x + 4.0, y, VIEW.w - 8.0, TITLE_H)));
        y += TITLE_H;
        let top = y;
        y += CARD_PAD;
        for item in items {
            out.items
                .push((item, RectF::new(ROW_X, y, ROW_W, item.height())));
            y += item.height();
        }
        y += CARD_PAD;
        out.cards.push(RectF::new(VIEW.x, top, VIEW.w, y - top));
        y += SECTION_GAP;
    }
    let content_h = y - SECTION_GAP + scroll - VIEW.y;
    out.max_scroll = (content_h - VIEW.h).max(0.0);
    out
}

/// Slider track inside its row.
fn slider_track(row: RectF) -> RectF {
    RectF::new(row.x, row.y + 22.0, row.w, 14.0)
}

/// Segmented bar inside its row.
fn segment_bar(row: RectF) -> RectF {
    RectF::new(row.x, row.y + 22.0, row.w, 28.0)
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

fn segment_index(bar: RectF, mx: f32, n: usize) -> usize {
    (((mx - bar.x) / bar.w).clamp(0.0, 0.999) * n as f32) as usize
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
        let max = layout(state, 0.0).max_scroll;
        self.settings_scroll
            .set((self.settings_scroll.get() - notches * WHEEL_STEP).clamp(0.0, max));
    }

    pub(super) fn settings_on_left_down(
        &mut self,
        mx: f32,
        my: f32,
        state: &AirPodsState,
        cfg: &mut AppConfig,
        actions: &mut Vec<UiAction>,
    ) {
        if !VIEW.contains(mx, my) {
            return;
        }
        let placed = layout(state, self.settings_scroll.get());
        let Some((item, row)) = placed.items.into_iter().find(|(_, r)| r.contains(mx, my)) else {
            return;
        };
        match item {
            Item::GlassStyle => {
                let bar = segment_bar(row);
                let next = GlassStyle::from_index(segment_index(bar, mx, 4));
                if bar.contains(mx, my) && cfg.glass_style != next {
                    cfg.glass_style = next;
                    actions.push(UiAction::SaveConfig);
                }
            }
            Item::GlassQuality => {
                let bar = segment_bar(row);
                let next = GlassQuality::from_index(segment_index(bar, mx, 3));
                if bar.contains(mx, my) && cfg.glass_quality != next {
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
                let value = match toggle {
                    Toggle::LaunchAtLogin => &mut cfg.run_on_startup,
                    Toggle::KeepOnTop => &mut cfg.keep_on_top,
                    Toggle::HomeAnimations => &mut cfg.home_animations,
                    Toggle::AutoRoute => &mut cfg.auto_switch_audio_output,
                    Toggle::UnmuteOnStart => &mut cfg.auto_unmute_on_start,
                    Toggle::SinglePod => &mut cfg.single_airpod_mode,
                    Toggle::StayPaused => &mut cfg.stay_paused_if_manual,
                    Toggle::LowBattery => &mut cfg.low_battery_notifications,
                };
                *value = !*value;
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
            Item::Quit => actions.push(UiAction::QuitApp),
        }
    }

    pub(super) fn render_settings_tab(
        &self,
        p: &D2DPainter,
        state: &AirPodsState,
        cfg: &AppConfig,
    ) {
        let max_scroll = layout(state, 0.0).max_scroll;
        let scroll = self.settings_scroll.get().clamp(0.0, max_scroll);
        self.settings_scroll.set(scroll);
        let placed = layout(state, scroll);
        let on_screen = |r: &RectF| r.bottom() > VIEW.y && r.y < VIEW.bottom();

        p.push_clip(VIEW);
        for (title, r) in placed.titles.iter().filter(|(_, r)| on_screen(r)) {
            p.text(
                title,
                *r,
                TextStyle::PopupTitle,
                TXT_PRIMARY,
                AlignH::Left,
                false,
            );
        }
        for card in placed.cards.iter().filter(|r| on_screen(r)) {
            p.draw_liquid_card(*card, 18.0, self.mouse, 0.0, None);
        }
        for (i, (item, row)) in placed.items.iter().enumerate() {
            if !on_screen(row) {
                continue;
            }
            self.render_settings_item(p, cfg, *item, *row);
            // Hairline between two switches or two shortcuts of the same card.
            if let Some((next, next_row)) = placed.items.get(i + 1) {
                let same_kind = matches!(
                    (item, next),
                    (Item::Toggle(_), Item::Toggle(_)) | (Item::Shortcut(_), Item::Shortcut(_))
                );
                if same_kind && (next_row.y - row.bottom()).abs() < 0.5 {
                    p.line(
                        row.x,
                        row.bottom(),
                        row.right(),
                        row.bottom(),
                        col(255, 255, 255, 0.07),
                        1.0,
                    );
                }
            }
        }
        p.pop_clip();

        // Scroll indicator, in the margin next to the cards
        if max_scroll > 0.0 {
            let track_h = VIEW.h - 24.0;
            let thumb_h = (track_h * VIEW.h / (VIEW.h + max_scroll)).max(24.0);
            let thumb_y = VIEW.y + 12.0 + (track_h - thumb_h) * (scroll / max_scroll);
            p.fill_solid_round(
                RectF::new(MAIN_W - 9.0, thumb_y, 3.0, thumb_h),
                1.5,
                col(255, 255, 255, 0.30),
            );
        }
    }

    fn render_settings_item(&self, p: &D2DPainter, cfg: &AppConfig, item: Item, row: RectF) {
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
            Item::Toggle(toggle) => {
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
            Item::Shortcut(slot) => self.render_shortcut(p, cfg, slot, row),
            Item::Updates => self.render_updates(p, row),
            Item::Quit => {
                let hov = self.hovers(row);
                p.fill_solid_round(row, 16.0, col(255, 69, 58, if hov { 0.32 } else { 0.14 }));
                p.stroke_solid_round(
                    row.inset(0.5),
                    15.5,
                    col(255, 69, 58, if hov { 0.72 } else { 0.42 }),
                    1.0,
                );
                p.text(
                    "Quit PodsControl",
                    row,
                    TextStyle::BodySemibold,
                    IOS_CORAL,
                    AlignH::Center,
                    false,
                );
            }
        }
    }

    fn hovers(&self, r: RectF) -> bool {
        self.mouse
            .is_some_and(|(x, y)| VIEW.contains(x, y) && r.contains(x, y))
    }

    /// Row label on the left with an optional value on the right.
    fn render_row_label(&self, p: &D2DPainter, row: RectF, label: &str, value: Option<&str>) {
        p.text(
            label,
            RectF::new(row.x, row.y + 2.0, row.w - 80.0, 18.0),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            false,
        );
        if let Some(value) = value {
            p.text(
                value,
                RectF::new(row.right() - 80.0, row.y + 2.0, 80.0, 18.0),
                TextStyle::CaptionMedium,
                IOS_CYAN,
                AlignH::Right,
                false,
            );
        }
    }

    fn render_segments(
        &self,
        p: &D2DPainter,
        row: RectF,
        label: &str,
        options: &[&str],
        active: usize,
        thumb_pos: f32,
    ) {
        self.render_row_label(p, row, label, None);
        let bar = segment_bar(row);
        p.fill_solid_round(bar, 14.0, col(117, 118, 122, 0.14));
        p.stroke_solid_round(bar, 14.0, col(255, 255, 255, 0.16), 0.85);
        let inner = bar.inset(2.5);
        let w = inner.w / options.len() as f32;
        let pos = thumb_pos.clamp(-0.08, options.len() as f32 - 0.92);
        let thumb = RectF::new(inner.x + pos * w, inner.y, w, inner.h);
        p.draw_liquid_lens(thumb, 11.5, 0.24, None);
        for (i, option) in options.iter().enumerate() {
            p.text(
                option,
                RectF::new(inner.x + i as f32 * w, inner.y, w, inner.h),
                if i == active {
                    TextStyle::CaptionMedium
                } else {
                    TextStyle::CaptionMuted
                },
                if i == active {
                    TXT_PRIMARY
                } else {
                    TXT_SECONDARY
                },
                AlignH::Center,
                false,
            );
        }
    }

    fn render_settings_slider(
        &self,
        p: &D2DPainter,
        cfg: &AppConfig,
        slider: DragSlider,
        row: RectF,
    ) {
        let percent = |v: f32| format!("{}%", (v * 100.0).round() as i32);
        let (label, value, norm, accent) = match slider {
            DragSlider::GlassTransparency => (
                "Transparency",
                percent(cfg.glass_transparency),
                cfg.glass_transparency,
                IOS_CYAN,
            ),
            DragSlider::GlassBlur => ("Blur", percent(cfg.glass_blur), cfg.glass_blur, IOS_BLUE),
            DragSlider::GlassDistortion => (
                "Edge Distortion",
                percent(cfg.glass_distortion),
                cfg.glass_distortion,
                IOS_MINT,
            ),
            DragSlider::LowBattery => (
                "Alert Below",
                format!("{}%", cfg.low_battery_threshold),
                (cfg.low_battery_threshold as f32 - 5.0) / 35.0,
                IOS_BLUE,
            ),
            DragSlider::RemoveToPauseDelay => (
                "Pause Delay",
                if cfg.remove_to_pause_delay_ms == 0 {
                    "Instant".to_string()
                } else {
                    format!("{:.1}s", cfg.remove_to_pause_delay_ms as f32 / 1000.0)
                },
                cfg.remove_to_pause_delay_ms as f32 / 3000.0,
                IOS_AMBER,
            ),
            DragSlider::MinRssi => (
                "Minimum Signal",
                format!("{} dBm", cfg.min_rssi_dbm),
                (cfg.min_rssi_dbm as f32 + 95.0) / 50.0,
                IOS_GREEN,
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
            accent,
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
        p.fill_solid_round(cap, 8.0, fill);
        p.stroke_solid_round(cap, 8.0, stroke, 0.9);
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
            _ => ("Check Now", IOS_BLUE_LIGHT),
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
        assert_eq!(last.0, Item::Quit);
        assert!((last.1.bottom() - VIEW.bottom()).abs() < 0.01);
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
