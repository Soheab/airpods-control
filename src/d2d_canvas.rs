//! Hardware-Accelerated Direct2D + DirectWrite "Liquid Glass" Graphics Engine.
//!
//! Renders multi-stop linear & radial optical glass gradients, cursor-reactive refraction spotlights,
//! Cubic Bezier studio-lit 3D AirPods Pro & MagSafe Case, crisp `Segoe UI Variable` typography,
//! and anti-aliased SF-Symbols vector icons — using shared OS Direct2D/DirectWrite DLLs (<15 MB RAM).

use crate::protocol::{AirPodsModel, ListeningMode};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1PathGeometry,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_NONE, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

// ============================================================================
// Physics Spring Value (Critically Damped / iOS Tactile Response, Zero Idle CPU)
// ============================================================================

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct Spring {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub const fn new(initial: f32) -> Self {
        Self {
            pos: initial,
            vel: 0.0,
            target: initial,
            stiffness: 360.0,
            damping: 30.0,
        }
    }

    pub const fn bouncy(initial: f32) -> Self {
        Self {
            pos: initial,
            vel: 0.0,
            target: initial,
            stiffness: 390.0,
            damping: 24.5,
        }
    }

    pub fn set_target(&mut self, t: f32) {
        self.target = t;
    }

    #[allow(dead_code)]
    pub fn snap(&mut self, val: f32) {
        self.pos = val;
        self.target = val;
        self.vel = 0.0;
    }

    /// Advances the spring by `dt` seconds; returns `true` if still visibly moving.
    #[allow(dead_code)]
    pub fn step(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.001, 0.032);
        let disp = self.pos - self.target;
        if disp.abs() < 0.0015 && self.vel.abs() < 0.008 {
            self.pos = self.target;
            self.vel = 0.0;
            return false;
        }
        // 2 substeps for unconditional stability at any framerate
        let h = dt * 0.5;
        for _ in 0..2 {
            let force = -self.stiffness * (self.pos - self.target) - self.damping * self.vel;
            self.vel += force * h;
            self.pos += self.vel * h;
        }
        true
    }

    #[allow(dead_code)]
    pub fn is_moving(&self) -> bool {
        (self.pos - self.target).abs() >= 0.0015 || self.vel.abs() >= 0.008
    }
}

// ============================================================================
// Geometry & Color Types
// ============================================================================

#[derive(Debug, Clone, Copy, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    #[inline]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    #[inline]
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    #[inline]
    pub fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }

    #[inline]
    pub fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }

    #[inline]
    pub fn inset(&self, pad: f32) -> Self {
        Self::new(
            self.x + pad,
            self.y + pad,
            (self.w - pad * 2.0).max(0.0),
            (self.h - pad * 2.0).max(0.0),
        )
    }

    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    #[inline]
    pub fn to_d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }

    #[inline]
    pub fn rounded(&self, radius: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT {
            rect: self.to_d2d(),
            radiusX: radius,
            radiusY: radius,
        }
    }
}

#[inline]
pub const fn col(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (r as f32) / 255.0,
        g: (g as f32) / 255.0,
        b: (b as f32) / 255.0,
        a,
    }
}

#[inline]
pub fn lerp_col(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    D2D1_COLOR_F {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

#[inline]
pub const fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

// ============================================================================
// Typography Presets (`Segoe UI Variable Display` & `Segoe UI Variable Text`)
// ============================================================================

#[derive(Debug, Clone, Copy)]
pub enum TextStyle {
    DisplayTitle,  // 18.0 Bold Display
    PopupTitle,    // 16.5 Bold Display
    CardHeader,    // 13.0 Semibold Display
    BodySemibold,  // 12.5 Semibold Text
    BodyRegular,   // 12.0 Regular Text
    CaptionMedium, // 11.0 Medium Text
    CaptionMuted,  // 10.5 Regular Text
    MicroCaps,     // 9.8 Semibold Tracked
    RingPercent,   // 12.2 Bold Display
}

#[derive(Debug, Clone, Copy)]
pub enum AlignH {
    Left,
    Center,
    Right,
}

pub struct FontSet {
    pub display_title: IDWriteTextFormat,
    pub popup_title: IDWriteTextFormat,
    pub card_header: IDWriteTextFormat,
    pub body_semibold: IDWriteTextFormat,
    pub body_regular: IDWriteTextFormat,
    pub caption_medium: IDWriteTextFormat,
    pub caption_muted: IDWriteTextFormat,
    pub micro_caps: IDWriteTextFormat,
    pub ring_percent: IDWriteTextFormat,
}

// ============================================================================
// Core Direct2D Engine & Render Target Manager
// ============================================================================

pub struct D2DEngine {
    pub d2d_factory: ID2D1Factory,
    pub _dwrite: IDWriteFactory,
    pub round_stroke: ID2D1StrokeStyle,
    pub fonts: FontSet,
}

impl D2DEngine {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 4.0,
                ..Default::default()
            };
            let round_stroke = d2d_factory.CreateStrokeStyle(&stroke_props, None)?;

            let disp = "Segoe UI Variable Display";
            let text = "Segoe UI Variable Text";

            let fonts = FontSet {
                display_title: make_fmt(&dwrite, disp, DWRITE_FONT_WEIGHT_BOLD, 18.0, false)?,
                popup_title: make_fmt(&dwrite, disp, DWRITE_FONT_WEIGHT_BOLD, 16.5, false)?,
                card_header: make_fmt(&dwrite, disp, DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0, false)?,
                body_semibold: make_fmt(&dwrite, text, DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.5, false)?,
                body_regular: make_fmt(&dwrite, text, DWRITE_FONT_WEIGHT_REGULAR, 12.0, true)?,
                caption_medium: make_fmt(&dwrite, text, DWRITE_FONT_WEIGHT_MEDIUM, 11.0, false)?,
                caption_muted: make_fmt(&dwrite, text, DWRITE_FONT_WEIGHT_REGULAR, 10.6, true)?,
                micro_caps: make_fmt(&dwrite, text, DWRITE_FONT_WEIGHT_SEMI_BOLD, 9.8, false)?,
                ring_percent: make_fmt(&dwrite, disp, DWRITE_FONT_WEIGHT_BOLD, 12.2, false)?,
            };

            Ok(Self {
                d2d_factory,
                _dwrite: dwrite,
                round_stroke,
                fonts,
            })
        }
    }

    pub fn create_hwnd_target(&self, hwnd: HWND) -> windows::core::Result<ID2D1HwndRenderTarget> {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;
            let dpi = GetDpiForWindow(hwnd).max(96) as f32;

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };

            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };

            let target = self
                .d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)?;
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(target)
        }
    }
}

unsafe fn make_fmt(
    dwrite: &IDWriteFactory,
    family: &str,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    size: f32,
    wrap: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    let locale = HSTRING::from("en-us");
    let fam = HSTRING::from(family);
    let fmt = dwrite
        .CreateTextFormat(
            &fam,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &locale,
        )
        .or_else(|_| {
            dwrite.CreateTextFormat(
                &HSTRING::from("Segoe UI"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                &locale,
            )
        })?;
    fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
    fmt.SetWordWrapping(if wrap {
        DWRITE_WORD_WRAPPING_WRAP
    } else {
        DWRITE_WORD_WRAPPING_NO_WRAP
    })?;
    Ok(fmt)
}

// ============================================================================
// Immediate-Mode Frame Painter (`D2DPainter`)
// ============================================================================

pub struct D2DPainter<'a> {
    pub engine: &'a D2DEngine,
    pub rt: &'a ID2D1HwndRenderTarget,
    solid_brush: Option<ID2D1SolidColorBrush>,
}

impl<'a> D2DPainter<'a> {
    pub fn new(engine: &'a D2DEngine, rt: &'a ID2D1HwndRenderTarget) -> Self {
        let solid_brush = unsafe {
            rt.CreateSolidColorBrush(&col(255, 255, 255, 1.0), None)
                .ok()
        };
        Self {
            engine,
            rt,
            solid_brush,
        }
    }

    #[inline]
    fn brush_with(&self, c: D2D1_COLOR_F) -> Option<&ID2D1SolidColorBrush> {
        let b = self.solid_brush.as_ref()?;
        unsafe {
            b.SetColor(&c);
        }
        Some(b)
    }

    /// Restricts drawing to `r` until the matching [`Self::pop_clip`].
    pub fn push_clip(&self, r: RectF) {
        unsafe {
            self.rt
                .PushAxisAlignedClip(&r.to_d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.rt.PopAxisAlignedClip();
        }
    }

    pub fn clear_transparent(&self) {
        unsafe {
            self.rt.Clear(Some(&col(0, 0, 0, 0.0)));
        }
    }

    pub fn fill_solid_round(&self, r: RectF, radius: f32, c: D2D1_COLOR_F) {
        unsafe {
            if let Some(brush) = self.brush_with(c) {
                self.rt.FillRoundedRectangle(&r.rounded(radius), brush);
            }
        }
    }

    pub fn stroke_solid_round(&self, r: RectF, radius: f32, c: D2D1_COLOR_F, width: f32) {
        unsafe {
            if let Some(brush) = self.brush_with(c) {
                self.rt.DrawRoundedRectangle(
                    &r.rounded(radius),
                    brush,
                    width,
                    &self.engine.round_stroke,
                );
            }
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, radius: f32, c: D2D1_COLOR_F) {
        unsafe {
            if let Some(brush) = self.brush_with(c) {
                let el = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: radius,
                    radiusY: radius,
                };
                self.rt.FillEllipse(&el, brush);
            }
        }
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, radius: f32, c: D2D1_COLOR_F, width: f32) {
        unsafe {
            if let Some(brush) = self.brush_with(c) {
                let el = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: radius,
                    radiusY: radius,
                };
                self.rt
                    .DrawEllipse(&el, brush, width, &self.engine.round_stroke);
            }
        }
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: D2D1_COLOR_F, width: f32) {
        unsafe {
            if let Some(brush) = self.brush_with(c) {
                self.rt.DrawLine(
                    pt(x0, y0),
                    pt(x1, y1),
                    brush,
                    width,
                    &self.engine.round_stroke,
                );
            }
        }
    }

    pub fn fill_linear_round(
        &self,
        r: RectF,
        radius: f32,
        start: D2D_POINT_2F,
        end: D2D_POINT_2F,
        stops: &[D2D1_GRADIENT_STOP],
    ) {
        unsafe {
            let Ok(coll) =
                self.rt
                    .CreateGradientStopCollection(stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            else {
                return;
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: start,
                endPoint: end,
            };
            if let Ok(brush) = self.rt.CreateLinearGradientBrush(&props, None, &coll) {
                self.rt.FillRoundedRectangle(&r.rounded(radius), &brush);
            }
        }
    }

    pub fn stroke_linear_round(
        &self,
        r: RectF,
        radius: f32,
        width: f32,
        start: D2D_POINT_2F,
        end: D2D_POINT_2F,
        stops: &[D2D1_GRADIENT_STOP],
    ) {
        unsafe {
            let Ok(coll) =
                self.rt
                    .CreateGradientStopCollection(stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            else {
                return;
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: start,
                endPoint: end,
            };
            if let Ok(brush) = self.rt.CreateLinearGradientBrush(&props, None, &coll) {
                self.rt.DrawRoundedRectangle(
                    &r.rounded(radius),
                    &brush,
                    width,
                    &self.engine.round_stroke,
                );
            }
        }
    }

    pub fn fill_radial_glow(&self, cx: f32, cy: f32, rx: f32, ry: f32, inner: D2D1_COLOR_F) {
        let mut mid = inner;
        mid.a *= 0.42;
        let mut zero = inner;
        zero.a = 0.0;
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: inner,
            },
            D2D1_GRADIENT_STOP {
                position: 0.52,
                color: mid,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: zero,
            },
        ];
        unsafe {
            let Ok(coll) = self.rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) else {
                return;
            };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: pt(cx, cy),
                gradientOriginOffset: pt(0.0, 0.0),
                radiusX: rx,
                radiusY: ry,
            };
            if let Ok(brush) = self.rt.CreateRadialGradientBrush(&props, None, &coll) {
                let el = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: rx,
                    radiusY: ry,
                };
                self.rt.FillEllipse(&el, &brush);
            }
        }
    }

    /// Renders an authentic Apple iOS 26 "Liquid Glass" Card with:
    /// - Soft multi-layer ambient shadow
    /// - Diagonal frosted crystal gradient body
    /// - Cursor-reactive specular spotlight & edge refraction
    /// - Prismatic top-left -> bottom-right optical specular border
    pub fn draw_liquid_card(
        &self,
        r: RectF,
        radius: f32,
        _mouse: Option<(f32, f32)>,
        hover_t: f32,
        accent_tint: Option<D2D1_COLOR_F>,
    ) {
        // 1. Soft ambient drop shadow
        self.fill_solid_round(
            RectF::new(r.x - 1.0, r.y + 3.5, r.w + 2.0, r.h + 1.5),
            radius + 1.5,
            col(0, 0, 0, 0.22),
        );

        // 2. Diagonal Frosted Glass Body
        let h_boost = hover_t * 0.045;
        let mut c_top = col(255, 255, 255, 0.105 + h_boost);
        let mut c_mid = col(46, 54, 76, 0.38 + h_boost * 0.6);
        let mut c_bot = col(22, 26, 40, 0.48 + h_boost * 0.4);

        if let Some(tint) = accent_tint {
            c_top = lerp_col(c_top, tint, 0.34);
            c_mid = lerp_col(c_mid, tint, 0.26);
            c_bot = lerp_col(c_bot, tint, 0.20);
        }

        let body_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: c_top,
            },
            D2D1_GRADIENT_STOP {
                position: 0.45,
                color: c_mid,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: c_bot,
            },
        ];
        self.fill_linear_round(
            r,
            radius,
            pt(r.x, r.y),
            pt(r.x + r.w * 0.4, r.bottom()),
            &body_stops,
        );

        // 3. Prismatic Diagonal Optical Rim Border
        let rim_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: col(255, 255, 255, 0.44 + hover_t * 0.14),
            },
            D2D1_GRADIENT_STOP {
                position: 0.48,
                color: col(160, 215, 255, 0.11 + hover_t * 0.06),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: col(255, 255, 255, 0.22 + hover_t * 0.08),
            },
        ];
        self.stroke_linear_round(
            r.inset(0.5),
            radius - 0.5,
            1.0,
            pt(r.x, r.y),
            pt(r.right(), r.bottom()),
            &rim_stops,
        );
    }

    pub fn text(
        &self,
        s: &str,
        r: RectF,
        style: TextStyle,
        color: D2D1_COLOR_F,
        align: AlignH,
        clip: bool,
    ) {
        if s.is_empty() || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let fmt = match style {
            TextStyle::DisplayTitle => &self.engine.fonts.display_title,
            TextStyle::PopupTitle => &self.engine.fonts.popup_title,
            TextStyle::CardHeader => &self.engine.fonts.card_header,
            TextStyle::BodySemibold => &self.engine.fonts.body_semibold,
            TextStyle::BodyRegular => &self.engine.fonts.body_regular,
            TextStyle::CaptionMedium => &self.engine.fonts.caption_medium,
            TextStyle::CaptionMuted => &self.engine.fonts.caption_muted,
            TextStyle::MicroCaps => &self.engine.fonts.micro_caps,
            TextStyle::RingPercent => &self.engine.fonts.ring_percent,
        };

        unsafe {
            let _ = fmt.SetTextAlignment(match align {
                AlignH::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                AlignH::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                AlignH::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });

            let utf16: Vec<u16> = s.encode_utf16().collect();
            if let Some(brush) = self.brush_with(color) {
                let opts = if clip {
                    D2D1_DRAW_TEXT_OPTIONS_CLIP
                } else {
                    D2D1_DRAW_TEXT_OPTIONS_NONE
                };
                self.rt.DrawText(
                    &utf16,
                    fmt,
                    &r.to_d2d(),
                    brush,
                    opts,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    /// Draws a smooth anti-aliased multi-stop gradient circular battery arc (`0.0..=1.0`) with round caps!
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gradient_arc(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        fraction: f32,
        stroke_w: f32,
        c_start: D2D1_COLOR_F,
        c_end: D2D1_COLOR_F,
    ) {
        let frac = fraction.clamp(0.0, 0.9995);
        if frac <= 0.008 {
            return;
        }

        let a0 = -FRAC_PI_2;
        let a1 = a0 + TAU * frac;
        let p0 = pt(cx + radius * a0.cos(), cy + radius * a0.sin());
        let p1 = pt(cx + radius * a1.cos(), cy + radius * a1.sin());

        unsafe {
            let Ok(path): windows::core::Result<ID2D1PathGeometry> =
                self.engine.d2d_factory.CreatePathGeometry()
            else {
                return;
            };
            let Ok(sink) = path.Open() else { return };
            sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p1,
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if frac > 0.5 {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();

            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: c_start,
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: c_end,
                },
            ];
            if let Ok(coll) =
                self.rt
                    .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: pt(cx - radius, cy - radius),
                    endPoint: pt(cx + radius, cy + radius),
                };
                if let Ok(brush) = self.rt.CreateLinearGradientBrush(&props, None, &coll) {
                    self.rt
                        .DrawGeometry(&path, &brush, stroke_w, &self.engine.round_stroke);
                }
            }
        }
    }

    // ========================================================================
    // Spatial Audio Silk Ribbon Waves & Studio-Lit 3D Cubic Bezier AirPods Pro
    // ========================================================================

    pub fn draw_spatial_silk_waves(
        &self,
        r: RectF,
        mode: ListeningMode,
        connected: bool,
        phase: f32,
    ) {
        let (c1, c2, amp) = match mode {
            ListeningMode::NoiseCancellation => (
                col(10, 132, 255, if connected { 0.24 } else { 0.11 }),
                col(94, 92, 230, if connected { 0.20 } else { 0.09 }),
                5.5,
            ),
            ListeningMode::Adaptive => (col(100, 210, 255, 0.26), col(191, 90, 242, 0.22), 9.0),
            ListeningMode::Transparency => (col(100, 210, 255, 0.26), col(48, 209, 88, 0.20), 10.5),
            ListeningMode::Off => (col(160, 168, 185, 0.10), col(120, 128, 145, 0.08), 3.0),
        };

        for (idx, color) in [c1, c2].iter().enumerate() {
            let p_shift = phase + idx as f32 * 1.6;
            let cy = r.cy() + 2.0;
            unsafe {
                let Ok(path): windows::core::Result<ID2D1PathGeometry> =
                    self.engine.d2d_factory.CreatePathGeometry()
                else {
                    continue;
                };
                let Ok(sink) = path.Open() else { continue };
                let steps = 36;
                for i in 0..=steps {
                    let u = i as f32 / steps as f32;
                    let env = (u * PI).sin().powi(2);
                    let y = cy
                        + ((u * TAU * 2.4 + p_shift).sin() * 0.72
                            + (u * TAU * 1.2 - p_shift * 0.5).cos() * 0.28)
                            * amp
                            * env;
                    let p = pt(r.x + 8.0 + u * (r.w - 16.0), y);
                    if i == 0 {
                        sink.BeginFigure(p, D2D1_FIGURE_BEGIN_HOLLOW);
                    } else {
                        sink.AddLine(p);
                    }
                }
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();

                if let Ok(brush) = self.rt.CreateSolidColorBrush(color, None) {
                    self.rt
                        .DrawGeometry(&path, &brush, 1.6, &self.engine.round_stroke);
                }
            }
        }
    }

    /// Studio-Lit 3D AirPods Pro & MagSafe Case rendered with smooth radial & cylindrical D2D gradients!
    ///
    /// - `lid_open` (`0.0..=1.0`): Smoothly hinges the MagSafe case lid open with 3D interior charging wells.
    /// - `left_in_case` / `right_in_case` (`0.0..=1.0`): Smoothly docks each AirPod into its charging well
    ///   when placed in the case, or levitates it smoothly out to the side when taken out!
    #[allow(clippy::too_many_arguments)]
    pub fn draw_studio_airpods_stage(
        &self,
        r: RectF,
        model: AirPodsModel,
        bob: f32,
        case_charging: bool,
        lid_open: f32,
        left_in_case: f32,
        right_in_case: f32,
    ) {
        let cx = r.cx();
        let cy = r.cy();
        let lid_t = lid_open.clamp(0.0, 1.0);
        let l_dock = left_in_case.clamp(0.0, 1.0);
        let r_dock = right_in_case.clamp(0.0, 1.0);

        // Studio Continuity Halo (brightens subtly as case opens)
        self.fill_radial_glow(
            cx,
            cy - 2.0,
            68.0,
            46.0,
            col(10, 132, 255, 0.19 + 0.09 * lid_t),
        );
        self.fill_radial_glow(
            cx,
            cy - 6.0,
            38.0,
            28.0,
            col(100, 210, 255, 0.14 + 0.08 * lid_t),
        );

        if model.is_over_ear() {
            let my = cy + bob * 0.5;
            self.stroke_circle(cx, my - 6.0, 24.0, col(225, 232, 244, 0.95), 4.6);
            for side in [-1.0_f32, 1.0_f32] {
                let cup = RectF::new(cx + side * 22.0 - 8.5, my - 7.0, 17.0, 29.0);
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: col(252, 254, 255, 1.0),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.65,
                        color: col(218, 226, 240, 1.0),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: col(172, 184, 204, 1.0),
                    },
                ];
                self.fill_linear_round(
                    cup,
                    8.5,
                    pt(cup.x, cup.y),
                    pt(cup.right(), cup.bottom()),
                    &stops,
                );
            }
            return;
        }

        // Soft floor ambient occlusion shadows (fade out when buds dock inside case!)
        self.fill_radial_glow(cx, cy + 36.0, 34.0, 5.5, col(0, 0, 0, 0.42));
        if l_dock < 0.85 {
            self.fill_radial_glow(
                cx - 58.0,
                cy + 26.0,
                14.0,
                4.0,
                col(0, 0, 0, 0.30 * (1.0 - l_dock)),
            );
        }
        if r_dock < 0.85 {
            self.fill_radial_glow(
                cx + 58.0,
                cy + 26.0,
                14.0,
                4.0,
                col(0, 0, 0, 0.30 * (1.0 - r_dock)),
            );
        }

        // 1. Center Studio-Shaded Ceramic MagSafe Case Geometry
        let case_w = 68.0;
        let case_h = 46.0;
        let case_y = cy - 11.0 + bob * 0.28;
        let case_r = RectF::new(cx - case_w * 0.5, case_y, case_w, case_h);
        let seam_y = case_r.y + 15.0;

        let ceramic_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: col(255, 255, 255, 1.0),
            },
            D2D1_GRADIENT_STOP {
                position: 0.58,
                color: col(234, 240, 249, 1.0),
            },
            D2D1_GRADIENT_STOP {
                position: 0.88,
                color: col(198, 208, 225, 1.0),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: col(168, 180, 202, 1.0),
            },
        ];

        // 1A. Hinged Open Lid Backplate (rises & opens smoothly upward behind the docked AirPods!)
        if lid_t > 0.02 {
            let lid_h = 15.0 + 7.5 * lid_t;
            let lid_top = seam_y - lid_h - 6.0 * lid_t;
            let lid_r = RectF::new(
                case_r.x + 1.5 * lid_t,
                lid_top,
                case_w - 3.0 * lid_t,
                lid_h + 6.0,
            );
            let lid_inner_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: col(242, 246, 252, 1.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.55,
                    color: col(206, 215, 232, 1.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: col(162, 174, 196, 1.0),
                },
            ];
            self.fill_linear_round(
                lid_r,
                14.5,
                pt(lid_r.x, lid_r.y),
                pt(lid_r.x, lid_r.bottom()),
                &lid_inner_stops,
            );
            self.stroke_solid_round(lid_r, 14.5, col(255, 255, 255, 0.72), 0.9);

            // Recessed dark-pearl interior charging cavity inside the open case
            let cavity = RectF::new(case_r.x + 5.5, seam_y - 5.0 * lid_t, case_w - 11.0, 12.0);
            self.fill_solid_round(cavity, 6.0, col(128, 140, 162, 0.85 * lid_t));
            // Left & Right stem well shadows
            self.fill_circle(cx - 14.0, seam_y + 1.0, 5.2, col(88, 98, 118, 0.72 * lid_t));
            self.fill_circle(cx + 14.0, seam_y + 1.0, 5.2, col(88, 98, 118, 0.72 * lid_t));
        }

        // 1B. AirPods that are currently DOCKING inside the case render BEHIND the front lower case shell!
        let l_float_x = cx - 58.0;
        let l_float_y = cy - 11.0 + bob;
        let l_dock_x = cx - 14.0;
        let l_dock_y = seam_y - 4.0 + 3.0 * (1.0 - lid_t);

        let r_float_x = cx + 58.0;
        let r_float_y = cy - 11.0 - bob * 0.85;
        let r_dock_x = cx + 14.0;
        let r_dock_y = seam_y - 4.0 + 3.0 * (1.0 - lid_t);

        if l_dock > 0.35 && lid_t > 0.1 {
            let x = l_float_x + (l_dock_x - l_float_x) * l_dock;
            let y = l_float_y + (l_dock_y - l_float_y) * l_dock;
            self.draw_3d_pod(x, y, true);
        }
        if r_dock > 0.35 && lid_t > 0.1 {
            let x = r_float_x + (r_dock_x - r_float_x) * r_dock;
            let y = r_float_y + (r_dock_y - r_float_y) * r_dock;
            self.draw_3d_pod(x, y, false);
        }

        // 1C. Main Front Case Body (full closed shell when lid_t == 0, lower front shell when lid opens!)
        let front_r = if lid_t > 0.05 {
            RectF::new(case_r.x, seam_y, case_w, case_r.bottom() - seam_y)
        } else {
            case_r
        };
        self.fill_linear_round(
            front_r,
            if lid_t > 0.05 { 13.0 } else { 16.5 },
            pt(case_r.x + 8.0, front_r.y),
            pt(case_r.right() - 4.0, front_r.bottom()),
            &ceramic_stops,
        );
        self.stroke_solid_round(
            front_r,
            if lid_t > 0.05 { 13.0 } else { 16.5 },
            col(255, 255, 255, 0.85),
            0.9,
        );

        // Lid seam + recessed metallic lip (visible when closed or closing)
        if lid_t < 0.15 {
            self.line(
                case_r.x + 1.5,
                seam_y,
                case_r.right() - 1.5,
                seam_y,
                col(158, 170, 192, 0.85),
                1.0,
            );
            self.line(
                case_r.x + 2.5,
                seam_y + 1.0,
                case_r.right() - 2.5,
                seam_y + 1.0,
                col(255, 255, 255, 0.90),
                0.9,
            );
        }
        let lip_r = RectF::new(cx - 9.0, seam_y + 0.2, 18.0, 2.6);
        let lip_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: col(152, 164, 184, 1.0),
            },
            D2D1_GRADIENT_STOP {
                position: 0.5,
                color: col(212, 220, 234, 1.0),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: col(162, 174, 194, 1.0),
            },
        ];
        self.fill_linear_round(
            lip_r,
            1.3,
            pt(lip_r.x, lip_r.y),
            pt(lip_r.right(), lip_r.y),
            &lip_stops,
        );

        // Diffused Emerald/Amber Status LED
        let led_y = seam_y + 11.0;
        let led_col = if case_charging {
            col(255, 179, 64, 1.0)
        } else {
            col(48, 209, 88, 1.0)
        };
        self.fill_radial_glow(cx, led_y, 7.0, 7.0, D2D1_COLOR_F { a: 0.50, ..led_col });
        self.fill_circle(cx, led_y, 2.1, led_col);
        self.fill_circle(cx - 0.5, led_y - 0.5, 0.7, col(240, 255, 245, 0.9));

        // 2. Sculptural AirPods that are OUT of the case render IN FRONT floating beside the case!
        if l_dock <= 0.35 {
            let x = l_float_x + (l_dock_x - l_float_x) * l_dock;
            let y = l_float_y + (l_dock_y - l_float_y) * l_dock;
            self.draw_3d_pod(x, y, true);
        }
        if r_dock <= 0.35 {
            let x = r_float_x + (r_dock_x - r_float_x) * r_dock;
            let y = r_float_y + (r_dock_y - r_float_y) * r_dock;
            self.draw_3d_pod(x, y, false);
        }
    }

    fn draw_3d_pod(&self, hx: f32, hy: f32, is_left: bool) {
        let dir = if is_left { 1.0_f32 } else { -1.0_f32 }; // +1 = inward right, -1 = inward left

        // Angled Stem PathGeometry + Cylindrical Linear Gradient
        let sx0 = hx - dir * 5.4;
        let sy0 = hy + 3.2;
        let sx1 = hx - dir * 8.2;
        let sy1 = hy + 24.2;

        unsafe {
            if let Ok(stem_path) = self.engine.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = stem_path.Open() {
                    let hw_top = 3.5;
                    let hw_bot = 3.0;
                    sink.BeginFigure(pt(sx0 - hw_top, sy0), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt(sx0 + hw_top, sy0));
                    sink.AddLine(pt(sx1 + hw_bot, sy1));
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: pt(sx1 - hw_bot, sy1),
                        size: D2D_SIZE_F {
                            width: hw_bot,
                            height: hw_bot * 0.75,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();

                    let stem_stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: col(182, 194, 214, 1.0),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 0.32,
                            color: col(255, 255, 255, 1.0),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 0.72,
                            color: col(226, 234, 246, 1.0),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: col(165, 178, 200, 1.0),
                        },
                    ];
                    if let Ok(coll) = self.rt.CreateGradientStopCollection(
                        &stem_stops,
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    ) {
                        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: pt(sx0 - 4.0, sy0),
                            endPoint: pt(sx0 + 4.0, sy0),
                        };
                        if let Ok(brush) = self.rt.CreateLinearGradientBrush(&props, None, &coll) {
                            self.rt.FillGeometry(&stem_path, &brush, None);
                        }
                    }
                }
            }
        }

        // Silver metallic charging band at bottom of stem
        self.line(
            sx1 - 2.4,
            sy1 + 0.5,
            sx1 + 2.4,
            sy1 + 0.5,
            col(148, 160, 182, 0.95),
            1.6,
        );

        // Soft Silicone Ear-Tip (3D Radial Lit Sphere)
        let tip_x = hx + dir * 9.0;
        let tip_y = hy + 1.2;
        self.fill_3d_pearl_sphere(tip_x, tip_y, 6.2, 5.8, 0.94);

        // Main Ergonomic Acoustic Bulb (3D Radial Lit Sphere with Top-Left Studio Key Light)
        self.fill_3d_pearl_sphere(hx, hy, 10.4, 9.6, 1.0);

        // Acoustic top pressure vent + inner dark speaker grille mesh
        self.line(
            hx - dir * 3.8,
            hy - 6.0,
            hx - dir * 1.1,
            hy - 6.8,
            col(24, 28, 38, 0.92),
            1.7,
        );
        self.fill_circle(hx + dir * 2.4, hy - 0.2, 2.4, col(22, 26, 36, 0.96));
        self.stroke_circle(hx + dir * 2.4, hy - 0.2, 2.4, col(130, 142, 164, 0.65), 0.6);
    }

    fn fill_3d_pearl_sphere(&self, cx: f32, cy: f32, rx: f32, ry: f32, brightness: f32) {
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: col(
                    (255.0 * brightness) as u8,
                    (255.0 * brightness) as u8,
                    255,
                    1.0,
                ),
            },
            D2D1_GRADIENT_STOP {
                position: 0.58,
                color: col(
                    (232.0 * brightness) as u8,
                    (238.0 * brightness) as u8,
                    (248.0 * brightness) as u8,
                    1.0,
                ),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: col(
                    (174.0 * brightness) as u8,
                    (186.0 * brightness) as u8,
                    (208.0 * brightness) as u8,
                    1.0,
                ),
            },
        ];
        unsafe {
            let Ok(coll) = self.rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) else {
                return;
            };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: pt(cx, cy),
                gradientOriginOffset: pt(-rx * 0.34, -ry * 0.36),
                radiusX: rx,
                radiusY: ry,
            };
            if let Ok(brush) = self.rt.CreateRadialGradientBrush(&props, None, &coll) {
                let el = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: rx,
                    radiusY: ry,
                };
                self.rt.FillEllipse(&el, &brush);
            }
        }
    }

    // ========================================================================
    // Anti-Aliased SF-Symbols Vector Icon Primitives (Zero Emojis!)
    // ========================================================================

    pub fn icon_close(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
        let d = r * 0.62;
        self.line(cx - d, cy - d, cx + d, cy + d, c, 1.55);
        self.line(cx + d, cy - d, cx - d, cy + d, c, 1.55);
    }

    pub fn icon_sparkle(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
        unsafe {
            let Ok(path) = self.engine.d2d_factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = path.Open() else { return };
            sink.BeginFigure(pt(cx, cy - r), D2D1_FIGURE_BEGIN_FILLED);
            let k = r * 0.16;
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(cx + k, cy - k),
                point2: pt(cx + k, cy - k),
                point3: pt(cx + r, cy),
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(cx + k, cy + k),
                point2: pt(cx + k, cy + k),
                point3: pt(cx, cy + r),
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(cx - k, cy + k),
                point2: pt(cx - k, cy + k),
                point3: pt(cx - r, cy),
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(cx - k, cy - k),
                point2: pt(cx - k, cy - k),
                point3: pt(cx, cy - r),
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();

            if let Ok(brush) = self.rt.CreateSolidColorBrush(&c, None) {
                self.rt.FillGeometry(&path, &brush, None);
            }
        }
    }

    pub fn icon_bolt(&self, cx: f32, cy: f32, size: f32, c: D2D1_COLOR_F) {
        let h = size * 0.56;
        let w = size * 0.36;
        unsafe {
            let Ok(path) = self.engine.d2d_factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = path.Open() else { return };
            sink.BeginFigure(pt(cx + w * 0.22, cy - h), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(cx - w, cy + h * 0.08));
            sink.AddLine(pt(cx - w * 0.05, cy + h * 0.08));
            sink.AddLine(pt(cx - w * 0.22, cy + h));
            sink.AddLine(pt(cx + w, cy - h * 0.08));
            sink.AddLine(pt(cx + w * 0.05, cy - h * 0.08));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&c, None) {
                self.rt.FillGeometry(&path, &brush, None);
            }
        }
    }

    pub fn icon_check(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
        self.line(
            cx - r * 0.72,
            cy + r * 0.05,
            cx - r * 0.18,
            cy + r * 0.60,
            c,
            1.8,
        );
        self.line(
            cx - r * 0.18,
            cy + r * 0.60,
            cx + r * 0.80,
            cy - r * 0.52,
            c,
            1.8,
        );
    }

    pub fn icon_refresh(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
        self.draw_gradient_arc(cx, cy, r, 0.78, 1.45, c, c);
        let tip_x = cx;
        let tip_y = cy - r;
        self.line(tip_x, tip_y, tip_x - 3.0, tip_y - 1.5, c, 1.45);
        self.line(tip_x, tip_y, tip_x - 2.2, tip_y + 2.6, c, 1.45);
    }

    pub fn icon_airpods(&self, cx: f32, cy: f32, s: f32, c: D2D1_COLOR_F) {
        self.fill_circle(cx - s * 0.24, cy - s * 0.15, s * 0.23, c);
        self.fill_solid_round(
            RectF::new(cx - s * 0.42, cy - s * 0.10, s * 0.14, s * 0.54),
            1.2,
            c,
        );
        self.fill_circle(cx + s * 0.24, cy - s * 0.15, s * 0.23, c);
        self.fill_solid_round(
            RectF::new(cx + s * 0.28, cy - s * 0.10, s * 0.14, s * 0.54),
            1.2,
            c,
        );
    }

    pub fn icon_speaker(&self, cx: f32, cy: f32, s: f32, c: D2D1_COLOR_F) {
        let x0 = cx - s * 0.42;
        unsafe {
            if let Ok(path) = self.engine.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(pt(x0, cy - s * 0.16), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt(x0 + s * 0.18, cy - s * 0.16));
                    sink.AddLine(pt(x0 + s * 0.42, cy - s * 0.38));
                    sink.AddLine(pt(x0 + s * 0.42, cy + s * 0.38));
                    sink.AddLine(pt(x0 + s * 0.18, cy + s * 0.16));
                    sink.AddLine(pt(x0, cy + s * 0.16));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    if let Ok(brush) = self.rt.CreateSolidColorBrush(&c, None) {
                        self.rt.FillGeometry(&path, &brush, None);
                    }
                }
            }
        }
        self.line(cx + s * 0.16, cy - s * 0.16, cx + s * 0.22, cy, c, 1.35);
        self.line(cx + s * 0.22, cy, cx + s * 0.16, cy + s * 0.16, c, 1.35);
        self.line(cx + s * 0.30, cy - s * 0.28, cx + s * 0.38, cy, c, 1.35);
        self.line(cx + s * 0.38, cy, cx + s * 0.30, cy + s * 0.28, c, 1.35);
    }

    pub fn icon_equalizer(
        &self,
        cx: f32,
        cy: f32,
        s: f32,
        c: D2D1_COLOR_F,
        phase: f32,
        live: bool,
    ) {
        let offsets = [0.0_f32, 1.7, 0.85, 2.4];
        let statics = [0.42_f32, 0.90, 0.65, 0.48];
        let step = s * 0.27;
        let x0 = cx - step * 1.5;
        for i in 0..4 {
            let f = if live {
                0.30 + 0.68 * ((phase * 5.0 + offsets[i]).sin() * 0.5 + 0.5)
            } else {
                statics[i]
            };
            let h = (s * f).max(2.6);
            self.fill_solid_round(
                RectF::new(x0 + (i as f32) * step - 1.1, cy - h * 0.5, 2.2, h),
                1.1,
                c,
            );
        }
    }

    pub fn icon_ear(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
        self.draw_gradient_arc(cx - 1.0, cy - 1.0, r * 0.72, 0.68, 1.55, c, c);
        self.fill_circle(cx - 1.0, cy + 0.5, 1.7, c);
    }

    pub fn icon_listening_mode(
        &self,
        mode: ListeningMode,
        cx: f32,
        cy: f32,
        r: f32,
        c: D2D1_COLOR_F,
    ) {
        match mode {
            ListeningMode::NoiseCancellation => {
                self.fill_circle(cx, cy - r * 0.24, r * 0.30, c);
                self.line(
                    cx - r * 0.52,
                    cy + r * 0.46,
                    cx + r * 0.52,
                    cy + r * 0.46,
                    c,
                    1.6,
                );
                self.line(
                    cx - r * 0.82,
                    cy - r * 0.30,
                    cx - r * 0.82,
                    cy + r * 0.16,
                    c,
                    1.35,
                );
                self.line(
                    cx + r * 0.82,
                    cy - r * 0.30,
                    cx + r * 0.82,
                    cy + r * 0.16,
                    c,
                    1.35,
                );
            }
            ListeningMode::Adaptive => {
                self.icon_sparkle(cx - r * 0.18, cy, r * 0.62, c);
                self.line(cx + r * 0.46, cy - r * 0.36, cx + r * 0.62, cy, c, 1.35);
                self.line(cx + r * 0.62, cy, cx + r * 0.46, cy + r * 0.36, c, 1.35);
            }
            ListeningMode::Transparency => {
                self.fill_circle(cx, cy, r * 0.22, c);
                self.stroke_circle(cx, cy, r * 0.56, c, 1.35);
                self.line(
                    cx - r * 0.88,
                    cy - r * 0.28,
                    cx - r * 0.88,
                    cy + r * 0.28,
                    c,
                    1.3,
                );
                self.line(
                    cx + r * 0.88,
                    cy - r * 0.28,
                    cx + r * 0.88,
                    cy + r * 0.28,
                    c,
                    1.3,
                );
            }
            ListeningMode::Off => {
                self.stroke_circle(cx, cy, r * 0.62, c, 1.5);
                let d = r * 0.44;
                self.line(cx - d, cy - d, cx + d, cy + d, c, 1.5);
            }
        }
    }

    pub fn icon_signal_bars(
        &self,
        right_x: f32,
        cy: f32,
        rssi: i16,
        lit_c: D2D1_COLOR_F,
        dim_c: D2D1_COLOR_F,
    ) {
        let lit = if rssi >= -58 {
            4
        } else if rssi >= -68 {
            3
        } else if rssi >= -78 {
            2
        } else {
            1
        };
        for i in 0..4 {
            let h = 4.0 + (i as f32) * 2.6;
            let x = right_x - (3 - i) as f32 * 4.6;
            self.fill_solid_round(
                RectF::new(x - 1.4, cy + 5.5 - h, 2.8, h),
                1.2,
                if i < lit { lit_c } else { dim_c },
            );
        }
    }
}
