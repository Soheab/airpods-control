//! Live-tunable Liquid Glass optical tokens.
//!
//! Computes glass transparency, rim brightness, sheen wash, chromatic edge dispersion,
//! and OS Acrylic tint alpha directly from the user's `AppConfig` settings
//! (`GlassStyle`, `glass_transparency`, `glass_hover_spotlight`).
//!
//! In **debug** builds, saving `glass-theme.json` in the workspace root still overrides
//! every value live in ~350ms with zero recompiles.

use crate::config::{AppConfig, GlassStyle};
use std::sync::{OnceLock, RwLock};

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(default)]
pub struct GlassTheme {
    // True when native Windows 11 Fluent Acrylic material is active
    pub is_acrylic: bool,
    pub acrylic_grain_alpha: f32,

    // OS-level Acrylic blur behind window (`SetWindowCompositionAttribute`)
    pub acrylic_alpha: u8,
    pub acrylic_r: u8,
    pub acrylic_g: u8,
    pub acrylic_b: u8,

    // Outer Window Shell
    pub shell_top_alpha: f32,
    pub shell_mid_alpha: f32,
    pub shell_bot_alpha: f32,
    pub shell_hairline_alpha: f32,
    pub shell_rim_top_alpha: f32,
    pub shell_rim_mid_alpha: f32,
    pub shell_rim_bot_alpha: f32,
    pub shell_specular_alpha: f32,

    // Cards (Hero, Bento tiles, Audio, Settings, Case popup)
    pub card_shadow_alpha: f32,
    pub card_top_alpha: f32,
    pub card_mid_alpha: f32,
    pub card_bot_alpha: f32,
    pub card_sheen_alpha: f32,
    pub card_hairline_alpha: f32,
    pub card_arc_top_alpha: f32,
    pub card_arc_bot_alpha: f32,
    pub card_rim_top_alpha: f32,
    pub card_rim_mid_alpha: f32,
    pub card_rim_bot_alpha: f32,
    pub card_edge_chroma: f32,

    // Segmented Tab Bar Track & Floating Lens Pill
    pub bar_fill_alpha: f32,
    pub bar_hairline_alpha: f32,
    pub bar_rim_alpha: f32,
    pub lens_top_alpha: f32,
    pub lens_mid_alpha: f32,
    pub lens_bot_alpha: f32,
    pub lens_chroma_strength: f32,
    pub lens_arc_top_alpha: f32,
    pub lens_arc_bot_alpha: f32,

    // Glass Buttons (Header Sparkle / Close / Popup Close)
    pub btn_top_alpha: f32,
    pub btn_bot_alpha: f32,
    pub btn_rim_alpha: f32,
    pub btn_hairline_alpha: f32,
}

impl GlassTheme {
    pub const DEFAULT: Self = Self {
        is_acrylic: false,
        acrylic_grain_alpha: 0.0,

        acrylic_alpha: 12,
        acrylic_r: 22,
        acrylic_g: 24,
        acrylic_b: 30,

        shell_top_alpha: 0.045,
        shell_mid_alpha: 0.022,
        shell_bot_alpha: 0.055,
        shell_hairline_alpha: 0.40,
        shell_rim_top_alpha: 0.54,
        shell_rim_mid_alpha: 0.16,
        shell_rim_bot_alpha: 0.34,
        shell_specular_alpha: 0.46,

        card_shadow_alpha: 0.10,
        card_top_alpha: 0.075,
        card_mid_alpha: 0.045,
        card_bot_alpha: 0.075,
        card_sheen_alpha: 0.095,
        card_hairline_alpha: 0.34,
        card_arc_top_alpha: 0.48,
        card_arc_bot_alpha: 0.20,
        card_rim_top_alpha: 0.52,
        card_rim_mid_alpha: 0.17,
        card_rim_bot_alpha: 0.34,
        card_edge_chroma: 0.34,

        bar_fill_alpha: 0.09,
        bar_hairline_alpha: 0.32,
        bar_rim_alpha: 0.24,
        lens_top_alpha: 0.22,
        lens_mid_alpha: 0.08,
        lens_bot_alpha: 0.14,
        lens_chroma_strength: 1.15,
        lens_arc_top_alpha: 0.62,
        lens_arc_bot_alpha: 0.30,

        btn_top_alpha: 0.14,
        btn_bot_alpha: 0.06,
        btn_rim_alpha: 0.42,
        btn_hairline_alpha: 0.32,
    };

    /// Computes optical tokens from the user's `GlassStyle` and `transparency` (`0.0..=1.0`).
    pub fn from_config(cfg: &AppConfig) -> Self {
        let tr = cfg.glass_transparency.clamp(0.0, 1.0);

        if cfg.glass_style.is_win11_acrylic() {
            // Authentic Windows 11 Fluent Dark Acrylic (#202020..#28282C luminosity + subtle 2.4% noise grain)
            // Transparency slider smoothly adjusts acrylic tint density from rich dark (#202020 @ 82%) to sheer (@ 16%).
            let op = 1.0 - tr * 0.80;
            let acrylic_alpha = (205.0 * op).round().clamp(24.0, 215.0) as u8;
            return Self {
                is_acrylic: true,
                acrylic_grain_alpha: 0.026,
                acrylic_alpha,
                acrylic_r: 32,
                acrylic_g: 32,
                acrylic_b: 35,

                shell_top_alpha: 0.04 + op * 0.06,
                shell_mid_alpha: 0.02 + op * 0.05,
                shell_bot_alpha: 0.05 + op * 0.08,
                shell_hairline_alpha: 0.45,
                shell_rim_top_alpha: 0.14,
                shell_rim_mid_alpha: 0.09,
                shell_rim_bot_alpha: 0.07,
                shell_specular_alpha: 0.12,

                card_shadow_alpha: 0.14,
                card_top_alpha: 0.06 + op * 0.05,
                card_mid_alpha: 0.05 + op * 0.04,
                card_bot_alpha: 0.06 + op * 0.05,
                card_sheen_alpha: 0.03,
                card_hairline_alpha: 0.26,
                card_arc_top_alpha: 0.12,
                card_arc_bot_alpha: 0.04,
                card_rim_top_alpha: 0.12,
                card_rim_mid_alpha: 0.08,
                card_rim_bot_alpha: 0.08,
                card_edge_chroma: 0.0,

                bar_fill_alpha: 0.16,
                bar_hairline_alpha: 0.28,
                bar_rim_alpha: 0.10,
                lens_top_alpha: 0.16,
                lens_mid_alpha: 0.12,
                lens_bot_alpha: 0.14,
                lens_chroma_strength: 0.0,
                lens_arc_top_alpha: 0.18,
                lens_arc_bot_alpha: 0.06,

                btn_top_alpha: 0.10,
                btn_bot_alpha: 0.08,
                btn_rim_alpha: 0.14,
                btn_hairline_alpha: 0.24,
            };
        }

        // opacity factor: 1.0 at tr=0 (rich), ~0.12 at tr=1 (ultra-clear crystal glass)
        let op = 1.0 - tr * 0.88;

        let (ac_base, sh_base, cd_base, ac_rgb, edge_chroma) = match cfg.glass_style {
            GlassStyle::Clear => (48.0, 0.09, 0.13, (22, 24, 30), 0.42),
            GlassStyle::Frosted => (115.0, 0.15, 0.19, (34, 36, 44), 0.28),
            GlassStyle::Tinted | GlassStyle::Acrylic => (165.0, 0.20, 0.24, (28, 34, 46), 0.20),
        };

        let acrylic_alpha = (ac_base * op).round().clamp(1.0, 220.0) as u8;
        let sh = sh_base * op;
        let cd = cd_base * op;

        Self {
            is_acrylic: false,
            acrylic_grain_alpha: 0.0,
            acrylic_alpha,
            acrylic_r: ac_rgb.0,
            acrylic_g: ac_rgb.1,
            acrylic_b: ac_rgb.2,

            shell_top_alpha: sh * 0.95,
            shell_mid_alpha: sh * 0.55,
            shell_bot_alpha: sh * 1.15,
            shell_hairline_alpha: 0.34 + op * 0.14,
            shell_rim_top_alpha: 0.48 + tr * 0.16,
            shell_rim_mid_alpha: 0.14 + tr * 0.06,
            shell_rim_bot_alpha: 0.28 + tr * 0.12,
            shell_specular_alpha: 0.42 + tr * 0.16,

            card_shadow_alpha: 0.08 + op * 0.10,
            card_top_alpha: cd * 1.10,
            card_mid_alpha: cd * 0.72,
            card_bot_alpha: cd * 1.05,
            card_sheen_alpha: 0.08 + tr * 0.04,
            card_hairline_alpha: 0.28 + op * 0.14,
            card_arc_top_alpha: 0.46 + tr * 0.16,
            card_arc_bot_alpha: 0.18 + tr * 0.10,
            card_rim_top_alpha: 0.48 + tr * 0.18,
            card_rim_mid_alpha: 0.15 + tr * 0.06,
            card_rim_bot_alpha: 0.30 + tr * 0.12,
            card_edge_chroma: edge_chroma,

            bar_fill_alpha: 0.06 + op * 0.14,
            bar_hairline_alpha: 0.28 + op * 0.12,
            bar_rim_alpha: 0.22 + tr * 0.10,
            lens_top_alpha: 0.20 + op * 0.10,
            lens_mid_alpha: 0.07 + op * 0.06,
            lens_bot_alpha: 0.12 + op * 0.08,
            lens_chroma_strength: 0.85 + tr * 0.55,
            lens_arc_top_alpha: 0.58 + tr * 0.14,
            lens_arc_bot_alpha: 0.26 + tr * 0.10,

            btn_top_alpha: 0.13 + op * 0.06,
            btn_bot_alpha: 0.05 + op * 0.05,
            btn_rim_alpha: 0.38 + tr * 0.12,
            btn_hairline_alpha: 0.28 + op * 0.10,
        }
    }
}

impl Default for GlassTheme {
    fn default() -> Self {
        Self::DEFAULT
    }
}

static ACTIVE_THEME: OnceLock<RwLock<GlassTheme>> = OnceLock::new();

fn active_store() -> &'static RwLock<GlassTheme> {
    ACTIVE_THEME.get_or_init(|| RwLock::new(GlassTheme::DEFAULT))
}

/// Applies the user's persisted `AppConfig` glass settings immediately.
pub fn apply_config(cfg: &AppConfig) {
    let next = GlassTheme::from_config(cfg);
    if let Ok(mut guard) = active_store().write() {
        *guard = next;
    }
}

#[inline]
pub fn current() -> GlassTheme {
    active_store()
        .read()
        .map(|g| *g)
        .unwrap_or(GlassTheme::DEFAULT)
}

#[cfg(debug_assertions)]
mod hot_reload {
    use super::{active_store, GlassTheme};
    use std::path::Path;
    use std::sync::{OnceLock, RwLock};
    use std::time::SystemTime;

    static LAST_MTIME: OnceLock<RwLock<Option<SystemTime>>> = OnceLock::new();
    const THEME_PATH: &str = "glass-theme.json";

    pub fn poll_reload() -> bool {
        let p = Path::new(THEME_PATH);
        let Ok(meta) = std::fs::metadata(p) else {
            return false;
        };
        let Ok(mtime) = meta.modified() else {
            return false;
        };

        let store = LAST_MTIME.get_or_init(|| RwLock::new(Some(mtime)));
        let needs_reload = store.read().map(|g| *g != Some(mtime)).unwrap_or(false);
        if !needs_reload {
            return false;
        }

        if let Ok(text) = std::fs::read_to_string(p) {
            if let Ok(theme) = serde_json::from_str::<GlassTheme>(&text) {
                if let Ok(mut g) = active_store().write() {
                    *g = theme;
                }
                if let Ok(mut m) = store.write() {
                    *m = Some(mtime);
                }
                return true;
            }
        }
        false
    }
}

#[inline]
pub fn poll_reload() -> bool {
    #[cfg(debug_assertions)]
    {
        hot_reload::poll_reload()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}
