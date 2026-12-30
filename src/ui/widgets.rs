//! Pieces shared by the Controls, Audio and Settings tabs, so they all look and scroll alike:
//! titled sections of rows, and the hover text of the whole window.

use super::*;

/// Visible area of a tab, below the tab bar.
pub(super) const VIEW: RectF = RectF {
    x: 14.0,
    y: 97.0,
    w: MAIN_W - 28.0,
    h: MAIN_H - 97.0 - 10.0,
};
pub(super) const ROW_X: f32 = 26.0;
pub(super) const ROW_W: f32 = MAIN_W - 52.0;
pub(super) const CARD_RADIUS: f32 = 18.0;
const TITLE_H: f32 = 30.0;
const CARD_PAD: f32 = 4.0;
const SECTION_GAP: f32 = 6.0;
/// Distance scrolled per wheel notch.
const WHEEL_STEP: f32 = 56.0;
/// How long the pointer rests on something before its hover text shows.
pub const HOVER_TEXT_DELAY: Duration = Duration::from_millis(450);

/// A scrolled tab: every title, card and row with its place on screen. Drawing and
/// hit-testing both use it, so click areas always match what is visible.
pub(super) struct Page<T> {
    pub titles: Vec<(&'static str, RectF)>,
    pub cards: Vec<RectF>,
    pub items: Vec<(T, RectF)>,
    pub content_h: f32,
    pub max_scroll: f32,
}

impl<T> Page<T> {
    pub fn new(
        sections: Vec<(&'static str, Vec<T>)>,
        height: impl Fn(&T) -> f32,
        scroll: f32,
    ) -> Self {
        let mut page = Page {
            titles: Vec::new(),
            cards: Vec::new(),
            items: Vec::new(),
            content_h: 0.0,
            max_scroll: 0.0,
        };
        let mut y = VIEW.y - scroll;
        for (title, items) in sections {
            page.titles
                .push((title, RectF::new(VIEW.x + 4.0, y, VIEW.w - 8.0, TITLE_H)));
            y += TITLE_H;
            let top = y;
            y += CARD_PAD;
            for item in items {
                let h = height(&item);
                page.items.push((item, RectF::new(ROW_X, y, ROW_W, h)));
                y += h;
            }
            y += CARD_PAD;
            page.cards.push(RectF::new(VIEW.x, top, VIEW.w, y - top));
            y += SECTION_GAP;
        }
        page.content_h = y - SECTION_GAP + scroll - VIEW.y;
        page.max_scroll = (page.content_h - VIEW.h).max(0.0);
        page
    }

    /// The row under a point of the visible area.
    pub fn at(self, mx: f32, my: f32) -> Option<(T, RectF)> {
        if !VIEW.contains(mx, my) {
            return None;
        }
        self.items.into_iter().find(|(_, r)| r.contains(mx, my))
    }
}

pub(super) fn scroll_by(offset: &Cell<f32>, notches: f32, max: f32) {
    offset.set((offset.get() - notches * WHEEL_STEP).clamp(0.0, max));
}

/// Slider track inside its row.
pub(super) fn slider_track(row: RectF) -> RectF {
    RectF::new(row.x, row.y + 22.0, row.w, 14.0)
}

/// Segmented bar inside its row.
pub(super) fn segment_bar(row: RectF) -> RectF {
    RectF::new(row.x, row.y + 22.0, row.w, 28.0)
}

pub(super) fn segment_at(bar: RectF, mx: f32, my: f32, n: usize) -> Option<usize> {
    bar.contains(mx, my)
        .then(|| (((mx - bar.x) / bar.w).clamp(0.0, 0.999) * n as f32) as usize)
}

/// Row heights of the shared rows.
pub(super) const SLIDER_ROW_H: f32 = 41.0;
pub(super) const SEGMENT_ROW_H: f32 = 55.0;
pub(super) const SWITCH_ROW_H: f32 = 41.0;

/// Round buttons in the header.
pub(super) fn header_button(from_right: usize) -> RectF {
    RectF::new(MAIN_W - 42.0 - 34.0 * from_right as f32, 16.0, 28.0, 28.0)
}

impl LiquidUiState {
    /// Whether the pointer is over a part of the scrolled area.
    pub(super) fn hovers(&self, r: RectF) -> bool {
        self.mouse
            .is_some_and(|(x, y)| VIEW.contains(x, y) && r.contains(x, y))
    }

    pub(super) fn render_page<T>(
        &self,
        p: &D2DPainter,
        page: &Page<T>,
        scroll: f32,
        divided: impl Fn(&T, &T) -> bool,
        draw: impl Fn(&T, RectF),
    ) {
        let on_screen = |r: &RectF| r.bottom() > VIEW.y && r.y < VIEW.bottom();
        p.push_clip(RectF::new(0.0, VIEW.y, MAIN_W, VIEW.h));
        for (title, r) in page.titles.iter().filter(|(_, r)| on_screen(r)) {
            p.text(
                title,
                *r,
                TextStyle::PopupTitle,
                TXT_PRIMARY,
                AlignH::Left,
                false,
            );
        }
        for card in page.cards.iter().filter(|r| on_screen(r)) {
            p.draw_liquid_card(*card, CARD_RADIUS, self.mouse, 0.0, None);
        }
        for (i, (item, row)) in page.items.iter().enumerate() {
            if !on_screen(row) {
                continue;
            }
            draw(item, *row);
            if let Some((next, next_row)) = page.items.get(i + 1) {
                if (next_row.y - row.bottom()).abs() < 0.5 && divided(item, next) {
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
        if page.max_scroll > 0.0 {
            let track_h = VIEW.h - 24.0;
            let thumb_h = (track_h * VIEW.h / (VIEW.h + page.max_scroll)).max(24.0);
            let thumb_y = VIEW.y + 12.0 + (track_h - thumb_h) * (scroll / page.max_scroll);
            p.fill_solid_round(
                RectF::new(MAIN_W - 9.0, thumb_y, 3.0, thumb_h),
                1.5,
                col(255, 255, 255, 0.30),
            );
        }
    }

    /// Row label on the left with an optional value on the right.
    pub(super) fn render_row_label(
        &self,
        p: &D2DPainter,
        row: RectF,
        label: &str,
        value: Option<&str>,
    ) {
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

    /// A label with a glass bar below it to pick one of a few options.
    pub(super) fn render_segments(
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
        let n = options.len() as f32;
        let inner = self.render_segment_track(p, bar, n, thumb_pos);
        let w = inner.w / n;
        for (i, option) in options.iter().enumerate() {
            let on = i == active;
            p.text(
                option,
                RectF::new(inner.x + i as f32 * w, inner.y, w, inner.h),
                if on {
                    TextStyle::CaptionMedium
                } else {
                    TextStyle::CaptionMuted
                },
                if on { TXT_PRIMARY } else { TXT_SECONDARY },
                AlignH::Center,
                false,
            );
        }
    }

    /// The bar and glass thumb of a segmented control. Returns the area the options share.
    pub(super) fn render_segment_track(
        &self,
        p: &D2DPainter,
        bar: RectF,
        n: f32,
        thumb_pos: f32,
    ) -> RectF {
        p.fill_solid_round(bar, 14.0, col(117, 118, 122, 0.14));
        p.stroke_solid_round(bar, 14.0, col(255, 255, 255, 0.16), 0.85);
        let inner = bar.inset(2.5);
        let w = inner.w / n;
        let thumb = RectF::new(
            inner.x + thumb_pos.clamp(-0.08, n - 0.92) * w,
            inner.y,
            w,
            inner.h,
        );
        p.draw_liquid_lens(thumb, 11.5, 0.24, None);
        inner
    }

    /// Hover text for whatever is under the pointer, and what it belongs to.
    fn hover_text(
        &self,
        state: &AirPodsState,
        cfg: &AppConfig,
        endpoints: &[AudioEndpointInfo],
    ) -> Option<(RectF, &'static str)> {
        let (mx, my) = self.mouse?;
        if self.mouse_down {
            return None;
        }
        let first =
            |list: &[(RectF, &'static str)]| list.iter().copied().find(|(r, _)| r.contains(mx, my));
        let header = first(&[
            (header_button(0), "Hide to tray"),
            (header_button(1), "Quit PodsControl"),
            (header_button(2), "Preview case popup"),
        ]);
        if header.is_some() {
            return header;
        }
        match self.shown_tab(state) {
            ActiveTab::Overview => first(&[
                (
                    Self::bento_left_rect(),
                    if cfg.auto_ear_detection {
                        "Click to stop pausing automatically"
                    } else {
                        "Click to pause when you take one out"
                    },
                ),
                (
                    Self::bento_right_rect(),
                    if cfg.show_case_popup {
                        "Click to turn off the popup"
                    } else {
                        "Click to turn on the popup"
                    },
                ),
                (Self::overview_prev_rect(), "Previous track"),
                (
                    Self::overview_play_rect(),
                    if state.media_playing { "Pause" } else { "Play" },
                ),
                (Self::overview_next_rect(), "Next track"),
                (Self::overview_vol_refresh_rect(), "Refresh volume"),
                (
                    Self::overview_mute_rect(),
                    if !state.connected_audio {
                        "Connect your AirPods first"
                    } else if state.airpods_muted {
                        "Unmute your AirPods"
                    } else {
                        "Mute your AirPods"
                    },
                ),
            ]),
            ActiveTab::Controls => self.controls_hover_text(mx, my, state),
            ActiveTab::AudioOutput => self.audio_hover_text(mx, my, endpoints),
            ActiveTab::Settings => self.settings_hover_text(mx, my, state),
        }
    }

    /// Draws the hover text once the pointer has rested long enough.
    pub(super) fn render_hover_text(
        &self,
        p: &D2DPainter,
        state: &AirPodsState,
        cfg: &AppConfig,
        endpoints: &[AudioEndpointInfo],
    ) {
        if self.hover_since.elapsed() < HOVER_TEXT_DELAY {
            return;
        }
        let Some((target, text)) = self.hover_text(state, cfg, endpoints) else {
            return;
        };
        let r = bubble_rect(target, text, self.window_height(state));
        p.fill_solid_round(
            RectF::new(r.x, r.y + 1.5, r.w, r.h),
            9.0,
            col(0, 0, 0, 0.35),
        );
        p.fill_solid_round(r, 9.0, col(28, 31, 42, 0.97));
        p.stroke_solid_round(r, 9.0, col(255, 255, 255, 0.22), 0.9);
        p.text(
            text,
            r,
            TextStyle::CaptionMedium,
            TXT_PRIMARY,
            AlignH::Center,
            false,
        );
    }
}

/// Places hover text below its target, or above it near the bottom edge.
fn bubble_rect(target: RectF, text: &str, window_h: f32) -> RectF {
    // Generous average glyph width for the 11pt caption font
    let w = (text.chars().count() as f32 * 6.0 + 18.0).min(MAIN_W - 16.0);
    let h = 24.0;
    let x = (target.cx() - w * 0.5).clamp(8.0, MAIN_W - 8.0 - w);
    let below = target.bottom() + 6.0;
    let y = if below + h > window_h - 8.0 {
        target.y - 6.0 - h
    } else {
        below
    };
    RectF::new(x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_text_stays_inside_the_window() {
        for target in [
            header_button(0),
            LiquidUiState::overview_vol_rect(),
            LiquidUiState::bento_left_rect(),
        ] {
            let r = bubble_rect(target, "Click to stop pausing automatically", MAIN_H);
            assert!(r.x >= 8.0 && r.right() <= MAIN_W - 8.0);
            assert!(r.y >= 0.0 && r.bottom() <= MAIN_H - 8.0);
            assert!(r.y >= target.bottom() || r.bottom() <= target.y);
        }
    }

    #[test]
    fn a_page_scrolls_exactly_to_its_end() {
        let sections = || vec![("A", vec![200.0_f32, 200.0]), ("B", vec![150.0])];
        let max = Page::new(sections(), |h| *h, 0.0).max_scroll;
        assert!(max > 0.0);
        let page = Page::new(sections(), |h| *h, max);
        assert!((page.cards[1].bottom() - VIEW.bottom()).abs() < 0.01);
    }
}
