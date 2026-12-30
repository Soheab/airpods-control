//! "Audio" tab: the playback devices, and the switches for automatic switching.

use super::settings::Toggle;
use super::widgets::*;
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Device(usize),
    NoDevices,
    Toggle(Toggle),
}

fn page(devices: usize, scroll: f32) -> Page<Item> {
    let list = if devices == 0 {
        vec![Item::NoDevices]
    } else {
        (0..devices).map(Item::Device).collect()
    };
    Page::new(
        vec![
            ("Output", list),
            (
                "Automation",
                vec![
                    Item::Toggle(Toggle::AutoRoute),
                    Item::Toggle(Toggle::UnmuteOnStart),
                ],
            ),
        ],
        |item| match item {
            Item::Device(_) | Item::NoDevices => 44.0,
            Item::Toggle(_) => SWITCH_ROW_H,
        },
        scroll,
    )
}

/// Refresh button on the line of the first title.
fn refresh_button(page: &Page<Item>) -> RectF {
    let title = page.titles[0].1;
    RectF::new(title.right() - 74.0, title.cy() - 12.0, 74.0, 24.0)
}

impl LiquidUiState {
    pub(super) fn scroll_audio(&mut self, notches: f32, endpoints: &[AudioEndpointInfo]) {
        let max = page(endpoints.len(), 0.0).max_scroll;
        scroll_by(&self.audio_scroll, notches, max);
    }

    pub(super) fn audio_on_left_down(
        &mut self,
        mx: f32,
        my: f32,
        cfg: &mut AppConfig,
        endpoints: &[AudioEndpointInfo],
        actions: &mut Vec<UiAction>,
    ) {
        let page = page(endpoints.len(), self.audio_scroll.get());
        if VIEW.contains(mx, my) && refresh_button(&page).contains(mx, my) {
            actions.push(UiAction::RefreshAudioEndpoints);
            return;
        }
        match page.at(mx, my) {
            Some((Item::Device(i), _)) if !endpoints[i].is_default => {
                actions.push(UiAction::SelectAudioEndpoint(endpoints[i].id.clone()));
            }
            Some((Item::Toggle(toggle), _)) => {
                toggle.flip(cfg);
                actions.push(UiAction::SaveConfig);
            }
            _ => {}
        }
    }

    pub(super) fn audio_hover_text(
        &self,
        mx: f32,
        my: f32,
        endpoints: &[AudioEndpointInfo],
    ) -> Option<(RectF, &'static str)> {
        let page = page(endpoints.len(), self.audio_scroll.get());
        let refresh = refresh_button(&page);
        if VIEW.contains(mx, my) && refresh.contains(mx, my) {
            return Some((refresh, "Look for new devices"));
        }
        match page.at(mx, my) {
            Some((Item::Device(i), row)) if !endpoints[i].is_default => {
                Some((row, "Play sound here"))
            }
            _ => None,
        }
    }

    pub(super) fn render_audio_tab(
        &self,
        p: &D2DPainter,
        endpoints: &[AudioEndpointInfo],
        phase: f32,
    ) {
        let max = page(endpoints.len(), 0.0).max_scroll;
        let scroll = self.audio_scroll.get().clamp(0.0, max);
        self.audio_scroll.set(scroll);
        let page = page(endpoints.len(), scroll);
        self.render_page(
            p,
            &page,
            scroll,
            |_, _| true,
            |item, row| match item {
                Item::Device(i) => self.render_device(p, &endpoints[*i], row, phase),
                Item::NoDevices => p.text(
                    "No playback devices found",
                    row,
                    TextStyle::BodyRegular,
                    TXT_SECONDARY,
                    AlignH::Left,
                    false,
                ),
                Item::Toggle(toggle) => self.render_toggle(p, *toggle, row),
            },
        );

        let btn = refresh_button(&page);
        if btn.y >= VIEW.y {
            self.render_small_pill(p, btn, "Refresh", None);
        }
    }

    fn render_device(&self, p: &D2DPainter, ep: &AudioEndpointInfo, row: RectF, phase: f32) {
        if self.hovers(row) && !ep.is_default {
            p.fill_solid_round(
                RectF::new(row.x - 6.0, row.y + 2.0, row.w + 12.0, row.h - 4.0),
                10.0,
                col(255, 255, 255, 0.055),
            );
        }
        let (ic_x, ic_y) = (row.x + 13.5, row.cy());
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
        let name = ep.name.to_lowercase();
        if name.contains("airpods") || name.contains("beats") {
            p.icon_airpods(ic_x, ic_y, 12.5, TXT_PRIMARY);
        } else {
            p.icon_speaker(ic_x, ic_y, 12.5, TXT_PRIMARY);
        }
        p.text(
            &ep.name,
            RectF::new(row.x + 37.0, row.y, row.w - 85.0, row.h),
            TextStyle::BodySemibold,
            TXT_PRIMARY,
            AlignH::Left,
            true,
        );
        if ep.is_default {
            p.icon_equalizer(row.right() - 26.0, ic_y, 11.5, IOS_CYAN, phase, true);
            p.icon_check(row.right() - 7.0, ic_y, 6.2, IOS_CYAN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn devices(n: usize) -> Vec<AudioEndpointInfo> {
        (0..n)
            .map(|i| AudioEndpointInfo {
                id: i.to_string(),
                name: format!("Device {i}"),
                is_default: i == 0,
            })
            .collect()
    }

    #[test]
    fn clicks_pick_the_device_and_flip_the_switch() {
        let endpoints = devices(3);
        let mut cfg = AppConfig::default();
        let mut ui = LiquidUiState::new(&cfg);
        let mut actions = Vec::new();
        for (item, row) in page(3, 0.0).items {
            if item != Item::Toggle(Toggle::UnmuteOnStart) {
                ui.audio_on_left_down(row.cx(), row.cy(), &mut cfg, &endpoints, &mut actions);
            }
        }
        // The first device already plays, so only the other two do something.
        assert!(matches!(&actions[0], UiAction::SelectAudioEndpoint(id) if id == "1"));
        assert!(matches!(&actions[1], UiAction::SelectAudioEndpoint(id) if id == "2"));
        assert!(matches!(actions[2], UiAction::SaveConfig));
        assert!(!cfg.auto_switch_audio_output && cfg.auto_unmute_on_start);
    }

    #[test]
    fn many_devices_scroll() {
        assert_eq!(page(5, 0.0).max_scroll, 0.0);
        assert!(page(12, 0.0).max_scroll > 0.0);
    }
}
