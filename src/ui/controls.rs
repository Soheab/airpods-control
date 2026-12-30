//! "Controls" tab: AirPods settings that need the AAP bridge (noise control, press and hold,
//! Conversation Awareness, ...). Without a bridge there is nothing to show, and the tab is hidden.
//!
//! The tab is a list of rows built from what the AirPods have reported, so settings a model
//! doesn't have are never shown. The same row list drives drawing and hit-testing, and the
//! list scrolls with the mouse wheel when it is taller than the window.

use super::*;
use crate::protocol::control;

/// Visible area of the tab (below the segmented tabs).
const VIEW: RectF = RectF {
    x: 14.0,
    y: 98.0,
    w: MAIN_W - 28.0,
    h: MAIN_H - 98.0 - 12.0,
};
const PAD: f32 = 10.0;
const ROW_X: f32 = 26.0;
const ROW_W: f32 = MAIN_W - 52.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwitchKind {
    Aap(u8),
    ConversationAwareness,
}

#[derive(Debug, Clone)]
enum Row {
    Header(&'static str),
    Text(String),
    NoiseModes(Vec<ListeningMode>),
    AdaptiveLevel(u8),
    Cycle {
        modes: Vec<ListeningMode>,
        mask: u8,
    },
    Switch {
        kind: SwitchKind,
        title: &'static str,
        sub: &'static str,
        on: bool,
    },
    Choice {
        id: u8,
        title: &'static str,
        options: [&'static str; 3],
        value: u8,
    },
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Header(_) => 28.0,
            // Rough wrap estimate for 12pt text in the row width.
            Row::Text(t) => {
                let per_line = (ROW_W / 6.1).max(1.0);
                let lines = (t.chars().count() as f32 / per_line).ceil().max(1.0);
                lines * 16.0 + 8.0
            }
            Row::NoiseModes(_) => 54.0,
            Row::AdaptiveLevel(_) => 46.0,
            Row::Cycle { .. } => 58.0,
            Row::Switch { .. } => 44.0,
            Row::Choice { .. } => 56.0,
        }
    }
}

fn mode_label(m: ListeningMode) -> &'static str {
    match m {
        ListeningMode::NoiseCancellation => "ANC",
        ListeningMode::Adaptive => "Adaptive",
        ListeningMode::Transparency => "Transp.",
        ListeningMode::Off => "Off",
    }
}

/// Whether the Controls tab has anything to show (it needs the AAP bridge).
pub(super) fn controls_available(state: &AirPodsState) -> bool {
    !rows(state).is_empty()
}

/// Whether noise control can be used right now: it needs the bridge and a model that has it.
pub(super) fn anc_available(state: &AirPodsState) -> bool {
    state.aap_bridge_connected && state.model.supports_anc()
}

/// Window height that fits the Controls tab, up to the tallest the window gets.
pub(super) fn controls_window_height(state: &AirPodsState) -> f32 {
    let (_, content_h) = layout(&rows(state), 0.0);
    (VIEW.y + content_h + 12.0).min(MAIN_H)
}

fn rows(state: &AirPodsState) -> Vec<Row> {
    let mut rows = Vec::new();
    if !state.aap_bridge_connected {
        return rows;
    }

    let s = &state.aap_settings;
    let model = state.model;
    let mut modes = vec![ListeningMode::NoiseCancellation];
    if model.supports_adaptive_and_conversation() {
        modes.push(ListeningMode::Adaptive);
    }
    modes.push(ListeningMode::Transparency);
    modes.push(ListeningMode::Off);

    if model.supports_anc() {
        rows.push(Row::Header("Noise Control"));
        // Off can be disabled on the AirPods; only show it then if it is the current mode.
        let off_hidden = s.flag(control::ALLOW_OFF_MODE) == Some(false)
            && state.listening_mode != ListeningMode::Off;
        rows.push(Row::NoiseModes(
            modes
                .iter()
                .copied()
                .filter(|m| !(off_hidden && *m == ListeningMode::Off))
                .collect(),
        ));
        if model.supports_adaptive_and_conversation() {
            if let Some(level) = s.value(control::ADAPTIVE_NOISE_LEVEL) {
                rows.push(Row::AdaptiveLevel(level.min(100)));
            }
        }
    }

    let mut press = Vec::new();
    if model.supports_anc() {
        if let Some(mask) = s.value(control::LISTENING_MODE_CYCLE) {
            press.push(Row::Cycle {
                modes: modes.clone(),
                mask,
            });
        }
    }
    for (id, title, options) in [
        (
            control::PRESS_SPEED,
            "Press Speed",
            ["Default", "Slower", "Slowest"],
        ),
        (
            control::PRESS_HOLD_DURATION,
            "Press and Hold Duration",
            ["Default", "Shorter", "Shortest"],
        ),
        (
            control::VOLUME_SWIPE_DURATION,
            "Volume Swipe Speed",
            ["Default", "Longer", "Longest"],
        ),
    ] {
        if let Some(value) = s.value(id) {
            press.push(Row::Choice {
                id,
                title,
                options,
                value,
            });
        }
    }
    if !press.is_empty() {
        rows.push(Row::Header("Press and Hold"));
        rows.extend(press);
    }

    let mut features = Vec::new();
    if model.supports_adaptive_and_conversation() {
        features.push(Row::Switch {
            kind: SwitchKind::ConversationAwareness,
            title: "Conversation Awareness",
            sub: "Lower media volume when you speak",
            on: state.conversation_awareness,
        });
    }
    for (id, title, sub) in [
        (
            control::PERSONALIZED_VOLUME,
            "Personalized Volume",
            "Adjust volume to your surroundings",
        ),
        (
            control::ONE_BUD_NOISE_CONTROL,
            "Noise Control with One AirPod",
            "Allow ANC with only one AirPod in",
        ),
        (
            control::ALLOW_OFF_MODE,
            "Allow Off Mode",
            "Offer Off as a noise control mode",
        ),
        (
            control::EAR_DETECTION,
            "Automatic Ear Detection",
            "On the AirPods (routing, auto-pause)",
        ),
        (
            control::VOLUME_SWIPE,
            "Volume Swipe",
            "Swipe the stem to change volume",
        ),
        (
            control::CASE_TONES,
            "Case Sounds",
            "Sounds from the charging case",
        ),
    ] {
        if let Some(on) = s.flag(id) {
            features.push(Row::Switch {
                kind: SwitchKind::Aap(id),
                title,
                sub,
                on,
            });
        }
    }
    if let Some(value) = s.value(control::MIC_MODE) {
        features.push(Row::Choice {
            id: control::MIC_MODE,
            title: "Microphone",
            options: ["Automatic", "Right", "Left"],
            value,
        });
    }
    if !features.is_empty() {
        rows.push(Row::Header("Features"));
        rows.extend(features);
    }

    if let Some(info) = &state.device_info {
        let mut line = format!("{} · Firmware {}", info.name, info.firmware_version);
        if !info.serial_number.is_empty() {
            line.push_str(&format!(" · Serial {}", info.serial_number));
        }
        rows.push(Row::Text(line));
    }
    rows
}

/// Rows with their top y on screen, for the current scroll offset.
fn layout(rows: &[Row], scroll: f32) -> (Vec<(f32, &Row)>, f32) {
    let mut y = VIEW.y + PAD - scroll;
    let mut placed = Vec::with_capacity(rows.len());
    for row in rows {
        placed.push((y, row));
        y += row.height();
    }
    let content_h = y + scroll - VIEW.y + PAD;
    (placed, content_h)
}

fn cells(r: RectF, n: usize) -> impl Iterator<Item = RectF> {
    let w = r.w / n.max(1) as f32;
    (0..n).map(move |i| RectF::new(r.x + i as f32 * w, r.y, w, r.h))
}

fn noise_strip(y: f32) -> RectF {
    RectF::new(ROW_X, y + 4.0, ROW_W, 46.0)
}

fn adaptive_track(y: f32) -> RectF {
    RectF::new(ROW_X + 4.0, y + 28.0, ROW_W - 8.0, 14.0)
}

fn chip_strip(y: f32) -> RectF {
    RectF::new(ROW_X, y + 24.0, ROW_W, 28.0)
}

fn choice_strip(y: f32) -> RectF {
    RectF::new(ROW_X, y + 22.0, ROW_W, 28.0)
}

/// Adaptive level for a pointer x over the slider, in steps of 5 to limit bridge traffic.
fn adaptive_value(track: RectF, mx: f32) -> u8 {
    let t = ((mx - track.x) / track.w).clamp(0.0, 1.0);
    ((t * 20.0).round() * 5.0) as u8
}

impl LiquidUiState {
    pub(super) fn render_controls_tab(&self, p: &D2DPainter, state: &AirPodsState) {
        let rows = rows(state);
        let (_, content_h) = layout(&rows, 0.0);
        // The card is only as tall as its rows; the window shrinks to match.
        let card = RectF {
            h: content_h.min(VIEW.h),
            ..VIEW
        };
        p.draw_liquid_card(card, 20.0, self.mouse, 0.0, None);

        let max_scroll = (content_h - VIEW.h).max(0.0);
        let scroll = self.controls_scroll.get().clamp(0.0, max_scroll);
        self.controls_scroll.set(scroll);
        self.controls_max_scroll.set(max_scroll);

        let (placed, _) = layout(&rows, scroll);
        p.push_clip(VIEW.inset(2.0));
        for (y, row) in placed {
            let h = row.height();
            if y + h < VIEW.y || y > VIEW.bottom() {
                continue;
            }
            self.render_controls_row(p, state, row, y, h);
        }
        p.pop_clip();

        // Scroll indicator
        if max_scroll > 0.0 {
            let track_h = VIEW.h - 24.0;
            let thumb_h = (track_h * VIEW.h / (VIEW.h + max_scroll)).max(24.0);
            let thumb_y = VIEW.y + 12.0 + (track_h - thumb_h) * (scroll / max_scroll);
            p.fill_solid_round(
                RectF::new(VIEW.right() - 6.0, thumb_y, 3.0, thumb_h),
                1.5,
                col(255, 255, 255, 0.28),
            );
        }
    }

    fn render_controls_row(&self, p: &D2DPainter, state: &AirPodsState, row: &Row, y: f32, h: f32) {
        match row {
            Row::Header(title) => {
                p.text(
                    title,
                    RectF::new(ROW_X, y + 6.0, ROW_W, 18.0),
                    TextStyle::CardHeader,
                    TXT_PRIMARY,
                    AlignH::Left,
                    false,
                );
            }
            Row::Text(text) => {
                p.text(
                    text,
                    RectF::new(ROW_X, y, ROW_W, h),
                    TextStyle::BodyRegular,
                    TXT_SECONDARY,
                    AlignH::Left,
                    false,
                );
            }
            Row::NoiseModes(modes) => {
                let strip = noise_strip(y);
                p.fill_solid_round(strip, 13.0, col(8, 10, 18, 0.44));
                for (cell, m) in cells(strip.inset(2.5), modes.len()).zip(modes) {
                    let sel = state.listening_mode == *m;
                    if sel {
                        p.fill_solid_round(cell, 10.5, col(10, 132, 255, 0.85));
                        p.stroke_solid_round(cell, 10.5, col(255, 255, 255, 0.32), 0.9);
                    }
                    let c = if sel { TXT_PRIMARY } else { TXT_SECONDARY };
                    p.icon_listening_mode(*m, cell.cx(), cell.y + 14.0, 8.2, c);
                    p.text(
                        mode_label(*m),
                        RectF::new(cell.x, cell.y + 24.0, cell.w, 16.0),
                        if sel {
                            TextStyle::CaptionMedium
                        } else {
                            TextStyle::CaptionMuted
                        },
                        c,
                        AlignH::Center,
                        false,
                    );
                }
            }
            Row::AdaptiveLevel(level) => {
                p.text(
                    "Adaptive Noise Level",
                    RectF::new(ROW_X, y + 4.0, ROW_W - 60.0, 18.0),
                    TextStyle::BodySemibold,
                    TXT_PRIMARY,
                    AlignH::Left,
                    false,
                );
                let label = match level {
                    0..=20 => "More noise",
                    80..=100 => "Less noise",
                    _ => "Balanced",
                };
                p.text(
                    label,
                    RectF::new(MAIN_W - 26.0 - 90.0, y + 4.0, 90.0, 18.0),
                    TextStyle::CaptionMedium,
                    TXT_SECONDARY,
                    AlignH::Right,
                    false,
                );
                self.render_capsule_slider(
                    p,
                    adaptive_track(y),
                    *level as f32 / 100.0,
                    col(10, 132, 255, 1.0),
                    self.dragging_slider == Some(DragSlider::AdaptiveLevel),
                );
            }
            Row::Cycle { modes, mask } => {
                p.text(
                    "Press and hold cycles between",
                    RectF::new(ROW_X, y + 2.0, ROW_W, 18.0),
                    TextStyle::BodySemibold,
                    TXT_PRIMARY,
                    AlignH::Left,
                    false,
                );
                for (cell, m) in cells(chip_strip(y), modes.len()).zip(modes) {
                    let on = mask & m.cycle_bit() != 0;
                    self.render_small_pill(
                        p,
                        cell.inset(2.0),
                        mode_label(*m),
                        on.then_some(col(10, 132, 255, 1.0)),
                    );
                }
            }
            Row::Switch { title, sub, on, .. } => {
                self.render_ios_switch_row(
                    p,
                    RectF::new(ROW_X, y, ROW_W, h),
                    title,
                    sub,
                    if *on { 1.0 } else { 0.0 },
                );
            }
            Row::Choice {
                title,
                options,
                value,
                ..
            } => {
                p.text(
                    title,
                    RectF::new(ROW_X, y + 2.0, ROW_W, 18.0),
                    TextStyle::BodySemibold,
                    TXT_PRIMARY,
                    AlignH::Left,
                    false,
                );
                for (i, cell) in cells(choice_strip(y), 3).enumerate() {
                    let sel = *value as usize == i;
                    self.render_small_pill(
                        p,
                        cell.inset(2.0),
                        options[i],
                        sel.then_some(col(10, 132, 255, 1.0)),
                    );
                }
            }
        }
    }

    /// Handles a click inside the Controls tab.
    pub(super) fn controls_on_left_down(
        &mut self,
        mx: f32,
        my: f32,
        state: &AirPodsState,
        actions: &mut Vec<UiAction>,
    ) {
        if !VIEW.contains(mx, my) {
            return;
        }
        let rows = rows(state);
        let (placed, _) = layout(&rows, self.controls_scroll.get());
        let Some((y, row)) = placed
            .into_iter()
            .find(|(y, row)| my >= *y && my < *y + row.height())
        else {
            return;
        };

        match row {
            Row::NoiseModes(modes) => {
                for (cell, m) in cells(noise_strip(y), modes.len()).zip(modes) {
                    if cell.contains(mx, my) {
                        actions.push(UiAction::SetListeningMode(*m));
                    }
                }
            }
            Row::AdaptiveLevel(level) => {
                let track = adaptive_track(y);
                if track.inset(-6.0).contains(mx, my) {
                    self.dragging_slider = Some(DragSlider::AdaptiveLevel);
                    self.adaptive_drag = Some((track, *level));
                    self.drag_adaptive(mx, actions);
                }
            }
            Row::Cycle { modes, mask } => {
                for (cell, m) in cells(chip_strip(y), modes.len()).zip(modes) {
                    if cell.contains(mx, my) {
                        let next = mask ^ m.cycle_bit();
                        // Press and hold needs at least two modes to switch between.
                        if next.count_ones() >= 2 {
                            actions.push(UiAction::SetAapControl(
                                control::LISTENING_MODE_CYCLE,
                                [next, 0, 0, 0],
                            ));
                        }
                    }
                }
            }
            Row::Switch { kind, on, .. } => match kind {
                SwitchKind::Aap(id) => actions.push(UiAction::SetAapControl(
                    *id,
                    [control::flag_byte(!on), 0, 0, 0],
                )),
                SwitchKind::ConversationAwareness => {
                    actions.push(UiAction::SetConversationAwareness(!on))
                }
            },
            Row::Choice { id, value, .. } => {
                for (i, cell) in cells(choice_strip(y), 3).enumerate() {
                    if cell.contains(mx, my) && *value as usize != i {
                        actions.push(UiAction::SetAapControl(*id, [i as u8, 0, 0, 0]));
                    }
                }
            }
            Row::Header(_) | Row::Text(_) => {}
        }
    }

    /// Updates the Adaptive level while its slider is dragged.
    pub(super) fn drag_adaptive(&mut self, mx: f32, actions: &mut Vec<UiAction>) {
        if let Some((track, last)) = self.adaptive_drag {
            let value = adaptive_value(track, mx);
            if value != last {
                self.adaptive_drag = Some((track, value));
                actions.push(UiAction::SetAapControl(
                    control::ADAPTIVE_NOISE_LEVEL,
                    [value, 0, 0, 0],
                ));
            }
        }
    }

    /// Scrolls the Controls tab.
    pub(super) fn scroll_controls(&mut self, notches: f32) {
        let next = self.controls_scroll.get() - notches * 48.0;
        self.controls_scroll
            .set(next.clamp(0.0, self.controls_max_scroll.get()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_value_steps_by_five() {
        let track = RectF::new(0.0, 0.0, 100.0, 10.0);
        assert_eq!(adaptive_value(track, -20.0), 0);
        assert_eq!(adaptive_value(track, 51.0), 50);
        assert_eq!(adaptive_value(track, 53.0), 55);
        assert_eq!(adaptive_value(track, 300.0), 100);
    }

    #[test]
    fn without_bridge_there_is_nothing_to_show() {
        let state = AirPodsState::default();
        assert!(rows(&state).is_empty());
        assert!(!controls_available(&state));
    }

    #[test]
    fn shows_only_reported_settings() {
        let mut state = AirPodsState {
            aap_bridge_connected: true,
            ..Default::default()
        };
        state
            .aap_settings
            .apply(control::VOLUME_SWIPE, [control::ON, 0, 0, 0]);
        let rows = rows(&state);
        let switches: Vec<_> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Switch { title, .. } => Some(*title),
                _ => None,
            })
            .collect();
        assert_eq!(switches, ["Conversation Awareness", "Volume Swipe"]);
        assert!(!rows.iter().any(|r| matches!(r, Row::Cycle { .. })));
    }

    #[test]
    fn noise_control_only_when_possible() {
        let mut state = AirPodsState {
            model: crate::protocol::AirPodsModel::AirPodsPro2UsbC,
            ..Default::default()
        };
        assert!(!anc_available(&state));
        state.aap_bridge_connected = true;
        assert!(anc_available(&state));

        let has_off = |state: &AirPodsState| {
            rows(state)
                .iter()
                .any(|r| matches!(r, Row::NoiseModes(m) if m.contains(&ListeningMode::Off)))
        };
        assert!(has_off(&state));
        state
            .aap_settings
            .apply(control::ALLOW_OFF_MODE, [control::OFF, 0, 0, 0]);
        assert!(!has_off(&state));
        state.listening_mode = ListeningMode::Off;
        assert!(has_off(&state));

        state.model = crate::protocol::AirPodsModel::AirPods3;
        assert!(!anc_available(&state));
        assert!(!rows(&state).iter().any(|r| matches!(r, Row::NoiseModes(_))));
    }

    #[test]
    fn layout_reports_content_height() {
        let rows = vec![
            Row::Header("A"),
            Row::Switch {
                kind: SwitchKind::Aap(1),
                title: "",
                sub: "",
                on: false,
            },
        ];
        let (placed, h) = layout(&rows, 0.0);
        assert_eq!(placed[1].0, VIEW.y + PAD + 28.0);
        assert_eq!(h, PAD + 28.0 + 44.0 + PAD);
    }
}
