//! Zero-D3D11 Pure-Rust SIMD-Friendly "Liquid Glass" Optical Refraction Engine.
//!
//! Replaces the 80 MB `d3d11.dll` + `d3dcompiler_47.dll` + GPU UMD driver footprint with a
//! <1.5 MB precomputed Sparse-Ring SDF Bevel LUT + O(1) half-resolution 3-pass separable
//! sliding-window Gaussian blur.
//!
//! Visual pipeline (mathematically matched to our HLSL reference):
//! - Analytic rounded-rectangle SDF (`sdRoundBox`) with silky 8-bit anti-aliased `24px` corners
//! - Curved glass bevel normal & real Snell-style edge refraction displacement
//! - Per-channel RGB chromatic dispersion & optical clarity along the curved bevel
//! - Continuous O(1) 3-box Gaussian frost blur (`0..24px`+) + saturation boost + smoky tint
//! - Directional Fresnel specular highlight, opposite bounce arc, and rim caustics
//! - Unchanged-pixel `BitBlt` skip so even `Ultra` mode uses ~0% CPU when the backdrop is static!

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowDisplayAffinity, GetWindowRect, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
    WDA_NONE,
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GlassShaderParams {
    pub size: [f32; 2],
    pub radius: f32,
    pub bevel: f32,
    pub blur_px: f32,
    pub refract_px: f32,
    pub chroma_px: f32,
    pub tint_alpha: f32,
    pub tint_color: [f32; 3],
    pub saturation: f32,
    pub rim_boost: f32,
    pub dpi_scale: f32,
    pub _pad: [f32; 2],
}

/// Set while a screenshot is being taken; the last captured backdrop is reused meanwhile.
static CAPTURE_PAUSED: AtomicBool = AtomicBool::new(false);

/// Compact 20-byte precomputed optical entry stored ONLY for pixels in the outer bevel ring.
#[derive(Clone, Copy, Default)]
struct BevelPixelLut {
    dst_idx: u32,   // pixel index (y * w + x)
    blur_fx: u16,   // half-res X in 12.4 fixed-point
    blur_fy: u16,   // half-res Y in 12.4 fixed-point
    sharp_idx: u32, // displaced full-res pixel index (for crisp rim & low-blur blend)
    r_idx: u32,     // chromatically shifted Red full-res/half-res index
    b_idx: u32,     // chromatically shifted Blue full-res/half-res index
    mask: u8,       // 0..=255 anti-aliased corner coverage
    sharp_mix: u8,  // 0..=255 bevel clarity mix
    chroma_mix: u8, // 0..=255 RGB dispersion mix
    add_r: u8,      // Fresnel specular + caustic Red lift
    add_g: u8,      // Fresnel specular + caustic Green lift
    add_b: u8,      // Fresnel specular + caustic Blue lift
}

pub struct LiquidGlassFx {
    w: u32,
    h: u32,
    hw: u32,
    hh: u32,
    // Reusable GDI capture DIB
    cap_dc: HDC,
    cap_dib: HBITMAP,
    cap_old: HGDIOBJ,
    cap_bits: *mut u8,
    // Previous raw capture for instant O(N) memcmp unchanged-backdrop detection
    prev_cap: Vec<u8>,
    has_captured: bool,
    cap_fresh_already_copied: bool,
    // Half-res separable blur ping-pong buffers (hw * hh * 4 bytes each, ~198 KB)
    half_a: Vec<u8>,
    half_b: Vec<u8>,
    // Full-res blurred RGB/BGRA cache for interior fast gather OR cached final output
    cached_bgra: Vec<u8>,
    cache_valid: bool,
    // Precomputed geometry & bevel refraction LUT (rebuilt ONLY when size/bevel/radius/refract change)
    lut_margin: u32,
    bevel_lut: Vec<BevelPixelLut>,
    lut_key: [u32; 7],
    // Last window pos & full shader params
    last_win_x: i32,
    last_win_y: i32,
    last_params: [u8; std::mem::size_of::<GlassShaderParams>()],
}

impl LiquidGlassFx {
    pub fn new() -> Option<Self> {
        Some(Self {
            w: 0,
            h: 0,
            hw: 0,
            hh: 0,
            cap_dc: HDC::default(),
            cap_dib: HBITMAP::default(),
            cap_old: HGDIOBJ::default(),
            cap_bits: std::ptr::null_mut(),
            prev_cap: Vec::new(),
            has_captured: false,
            cap_fresh_already_copied: false,
            half_a: Vec::new(),
            half_b: Vec::new(),
            cached_bgra: Vec::new(),
            cache_valid: false,
            lut_margin: 0,
            bevel_lut: Vec::new(),
            lut_key: [u32::MAX; 7],
            last_win_x: i32::MIN,
            last_win_y: i32::MIN,
            last_params: [0u8; std::mem::size_of::<GlassShaderParams>()],
        })
    }

    /// Excludes `hwnd` from screen capture so capturing directly underneath it never causes feedback,
    /// or makes it visible to screenshots again. Waits for DWM to apply a new exclusion, so the
    /// next backdrop capture cannot contain the window itself.
    pub fn set_excluded_from_capture(hwnd: HWND, excluded: bool) {
        let want = if excluded {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        unsafe {
            let mut current = 0u32;
            if GetWindowDisplayAffinity(hwnd, &mut current).is_ok() && current == want.0 {
                return;
            }
            if SetWindowDisplayAffinity(hwnd, want).is_ok() && excluded {
                let _ = DwmFlush();
                let _ = DwmFlush();
            }
        }
    }

    /// Freezes backdrop captures while our windows are visible to screenshots.
    pub fn set_capture_paused(paused: bool) {
        CAPTURE_PAUSED.store(paused, Ordering::Relaxed);
    }

    fn ensure_size(&mut self, w: u32, h: u32) -> bool {
        if self.w == w && self.h == h && !self.cap_bits.is_null() {
            return true;
        }
        self.release_size_resources();
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(dib) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(mem_dc);
                return false;
            };
            let old_obj = SelectObject(mem_dc, dib);

            let hw = (w / 2).max(1);
            let hh = (h / 2).max(1);

            self.w = w;
            self.h = h;
            self.hw = hw;
            self.hh = hh;
            self.cap_dc = mem_dc;
            self.cap_dib = dib;
            self.cap_old = old_obj;
            self.cap_bits = bits as *mut u8;
            self.prev_cap.resize((w * h * 4) as usize, 0);
            self.half_a.resize((hw * hh * 4) as usize, 0);
            self.half_b.resize((hw * hh * 4) as usize, 0);
            self.has_captured = false;
            self.cap_fresh_already_copied = false;
            self.cache_valid = false;
            self.lut_key = [u32::MAX; 7];
            true
        }
    }

    fn release_size_resources(&mut self) {
        unsafe {
            if !self.cap_dc.is_invalid() {
                if !self.cap_old.is_invalid() {
                    let _ = SelectObject(self.cap_dc, self.cap_old);
                }
                let _ = DeleteDC(self.cap_dc);
            }
            if !self.cap_dib.is_invalid() {
                let _ = DeleteObject(self.cap_dib);
            }
        }
        self.cap_dc = HDC::default();
        self.cap_dib = HBITMAP::default();
        self.cap_old = HGDIOBJ::default();
        self.cap_bits = std::ptr::null_mut();
        self.cache_valid = false;
        self.has_captured = false;
    }

    /// Lightweight probe for `Ultra` mode: captures the desktop rect and returns `true` ONLY
    /// if any background pixel behind `hwnd` actually changed since the last frame!
    /// When the desktop behind the window is static, `Ultra` skips Direct2D + `UpdateLayeredWindow` completely!
    pub fn poll_backdrop_changed(&mut self, hwnd: HWND, w: u32, h: u32) -> bool {
        if CAPTURE_PAUSED.load(Ordering::Relaxed) || w == 0 || h == 0 || !self.ensure_size(w, h) {
            return false;
        }
        unsafe {
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_err() {
                return false;
            }
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                return false;
            }
            let _ = BitBlt(
                self.cap_dc,
                0,
                0,
                w as i32,
                h as i32,
                screen_dc,
                rc.left,
                rc.top,
                SRCCOPY,
            );
            let _ = ReleaseDC(None, screen_dc);
            self.last_win_x = rc.left;
            self.last_win_y = rc.top;

            let len = (w * h * 4) as usize;
            let live = std::slice::from_raw_parts(self.cap_bits, len);
            if self.has_captured && live == self.prev_cap.as_slice() {
                return false;
            }
            self.prev_cap.copy_from_slice(live);
            self.has_captured = true;
            self.cap_fresh_already_copied = true;
            self.cache_valid = false;
            true
        }
    }

    fn ensure_lut(&mut self, params: &GlassShaderParams) {
        let key = [
            self.w,
            self.h,
            params.radius.to_bits(),
            params.bevel.to_bits(),
            params.refract_px.to_bits(),
            params.chroma_px.to_bits(),
            params.rim_boost.to_bits(),
        ];
        if key == self.lut_key {
            return;
        }
        self.lut_key = key;

        let w = self.w;
        let h = self.h;
        let hw = self.hw;
        let hh = self.hh;
        let wf = w as f32;
        let hf = h as f32;
        let half_w = wf * 0.5;
        let half_h = hf * 0.5;
        let bx = half_w - 0.5;
        let by = half_h - 0.5;
        let rad = params.radius.max(1.0);
        let bev = params.bevel.max(1.0);

        let margin = (rad.max(bev).ceil() as u32 + 2).min(w / 2).min(h / 2);
        self.lut_margin = margin;
        self.bevel_lut.clear();

        // Normalized light direction (-0.55, -0.83)
        let l_len = (0.55_f32 * 0.55 + 0.83 * 0.83).sqrt();
        let lx = -0.55 / l_len;
        let ly = -0.83 / l_len;

        let max_fx = ((hw.saturating_sub(1)) * 16) as f32;
        let max_fy = ((hh.saturating_sub(1)) * 16) as f32;

        for y in 0..h {
            let in_y_mid = y >= margin && y < h - margin;
            let py = (y as f32 + 0.5) - half_h;
            for x in 0..w {
                if in_y_mid && x >= margin && x < w - margin {
                    continue;
                }
                let px = (x as f32 + 0.5) - half_w;
                let d = sd_round_box(px, py, bx, by, rad);
                let mask_f = (0.5 - d).clamp(0.0, 1.0);
                if mask_f <= 0.002 {
                    self.bevel_lut.push(BevelPixelLut {
                        dst_idx: y * w + x,
                        mask: 0,
                        ..Default::default()
                    });
                    continue;
                }

                let dist_in = (-d).max(0.0);
                let bevel_t = (1.0 - dist_in / bev).clamp(0.0, 1.0);
                let lens = bevel_t * bevel_t * (3.0 - 2.0 * bevel_t);
                let (nx, ny) = sd_round_box_grad(px, py, bx, by, rad);

                let disp_x = -nx * (lens * params.refract_px);
                let disp_y = -ny * (lens * params.refract_px);

                let sx = (x as f32 + 0.5 + disp_x).clamp(0.5, wf - 0.5);
                let sy = (y as f32 + 0.5 + disp_y).clamp(0.5, hf - 0.5);

                // Half-res 12.4 fixed-point coords for bilinear blur sampling
                let hfx = ((sx * 0.5 - 0.5).max(0.0) * 16.0).clamp(0.0, max_fx) as u16;
                let hfy = ((sy * 0.5 - 0.5).max(0.0) * 16.0).clamp(0.0, max_fy) as u16;

                let sharp_x = (sx as u32).min(w - 1);
                let sharp_y = (sy as u32).min(h - 1);
                let sharp_idx = sharp_y * w + sharp_x;

                let ch_x = -nx * (lens * params.chroma_px);
                let ch_y = -ny * (lens * params.chroma_px);
                let rx = ((sx + ch_x).clamp(0.0, wf - 1.0) as u32).min(w - 1);
                let ry = ((sy + ch_y).clamp(0.0, hf - 1.0) as u32).min(h - 1);
                let bx_i = ((sx - ch_x).clamp(0.0, wf - 1.0) as u32).min(w - 1);
                let by_i = ((sy - ch_y).clamp(0.0, hf - 1.0) as u32).min(h - 1);

                // Fresnel specular sheen + opposite bounce + subtle rim caustic
                let f_dot = nx * lx + ny * ly;
                let b2 = bevel_t * bevel_t;
                let b4 = b2 * b2;
                let top_spec = f_dot.max(0.0) * (b2 * bevel_t.sqrt()) * 0.24 * params.rim_boost;
                let bot_bounce = (-f_dot).max(0.0) * (b2 * bevel_t) * 0.11 * params.rim_boost;
                let edge_lift = b4 * 0.10 * params.rim_boost;
                let white_lift = top_spec + bot_bounce + edge_lift;
                let rim_caustic = (b4 * bevel_t) * 0.09 * params.rim_boost;

                let ar = ((white_lift + 0.22 * (-f_dot).max(0.0) * rim_caustic) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let ag = ((white_lift + 0.12 * rim_caustic * rim_caustic) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let ab = ((white_lift + 0.35 * f_dot.max(0.0) * rim_caustic) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;

                let c_mix = if lens > 0.01 && params.chroma_px > 0.05 {
                    ((lens * 0.85).clamp(0.0, 1.0) * 255.0).round() as u8
                } else {
                    0
                };
                let s_mix = ((lens * 0.35).clamp(0.0, 1.0) * 255.0).round() as u8;

                self.bevel_lut.push(BevelPixelLut {
                    dst_idx: y * w + x,
                    blur_fx: hfx,
                    blur_fy: hfy,
                    sharp_idx,
                    r_idx: ry * w + rx,
                    b_idx: by_i * w + bx_i,
                    mask: (mask_f * 255.0).round() as u8,
                    sharp_mix: s_mix,
                    chroma_mix: c_mix,
                    add_r: ar,
                    add_g: ag,
                    add_b: ab,
                });
            }
        }
    }

    /// Captures the live desktop pixels behind `hwnd`, runs the O(1) separable frost blur +
    /// sparse-ring SDF bevel refraction, and writes premultiplied BGRA into `out_bgra`.
    pub fn render_refracted_backdrop(
        &mut self,
        hwnd: HWND,
        w: u32,
        h: u32,
        params: &GlassShaderParams,
        force_capture: bool,
        out_bgra: &mut [u8],
    ) -> bool {
        let need_bytes = (w * h * 4) as usize;
        if w == 0 || h == 0 || out_bgra.len() < need_bytes || !self.ensure_size(w, h) {
            return false;
        }

        unsafe {
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_err() {
                return false;
            }
            let moved = rc.left != self.last_win_x || rc.top != self.last_win_y;
            let params_bytes = std::slice::from_raw_parts(
                params as *const _ as *const u8,
                std::mem::size_of::<GlassShaderParams>(),
            );
            let params_changed = params_bytes != self.last_params.as_slice();

            if !force_capture
                && !moved
                && !params_changed
                && self.cache_valid
                && self.cached_bgra.len() == need_bytes
            {
                out_bgra[..need_bytes].copy_from_slice(&self.cached_bgra);
                return true;
            }

            let mut pixels_changed = !self.has_captured;
            if self.cap_fresh_already_copied {
                self.cap_fresh_already_copied = false;
                pixels_changed = true;
            } else if !self.has_captured
                || ((force_capture || moved) && !CAPTURE_PAUSED.load(Ordering::Relaxed))
            {
                let screen_dc = GetDC(None);
                if !screen_dc.is_invalid() {
                    let _ = BitBlt(
                        self.cap_dc,
                        0,
                        0,
                        w as i32,
                        h as i32,
                        screen_dc,
                        rc.left,
                        rc.top,
                        SRCCOPY,
                    );
                    let _ = ReleaseDC(None, screen_dc);
                    self.last_win_x = rc.left;
                    self.last_win_y = rc.top;

                    let live = std::slice::from_raw_parts(self.cap_bits, need_bytes);
                    if !self.has_captured || live != self.prev_cap.as_slice() {
                        self.prev_cap.copy_from_slice(live);
                        self.has_captured = true;
                        pixels_changed = true;
                    }
                }
            }

            // Even on forced capture (e.g. Ultra tick), if the screen pixels behind us didn't
            // actually change and params didn't change, reuse cached output immediately!
            if !pixels_changed
                && !params_changed
                && self.cache_valid
                && self.cached_bgra.len() == need_bytes
            {
                out_bgra[..need_bytes].copy_from_slice(&self.cached_bgra);
                return true;
            }

            self.ensure_lut(params);
            let raw_src = std::slice::from_raw_parts(self.cap_bits, need_bytes);

            // Step 1: Downsample 2x2 -> half_a, then run 3-pass separable O(1) box-Gaussian blur
            let hw = self.hw as usize;
            let hh = self.hh as usize;
            let wu = w as usize;
            let hu = h as usize;
            downsample_2x2(raw_src, wu, hu, &mut self.half_a, hw, hh);

            let half_blur_r = ((params.blur_px * 0.32).round() as usize).min(28);
            if half_blur_r >= 1 {
                for _ in 0..3 {
                    box_blur_h(&self.half_a, &mut self.half_b, hw, hh, half_blur_r);
                    box_blur_v(&self.half_b, &mut self.half_a, hw, hh, half_blur_r);
                }
            }

            // Smooth blend for very low blur settings (`blur_px` in 0..3.0) so 0% blur is razor-sharp!
            let blur_weight = ((params.blur_px / 2.6).clamp(0.0, 1.0) * 256.0).round() as u32;
            let sat_fp = (params.saturation.clamp(0.0, 3.0) * 256.0).round() as i32;
            let tint_a = (params.tint_alpha.clamp(0.0, 1.0) * 256.0).round() as u32;
            let inv_tint_a = 256 - tint_a;
            let tint_r = (params.tint_color[0].clamp(0.0, 1.0) * 255.0).round() as u32;
            let tint_g = (params.tint_color[1].clamp(0.0, 1.0) * 255.0).round() as u32;
            let tint_b = (params.tint_color[2].clamp(0.0, 1.0) * 255.0).round() as u32;

            // Step 2A: Fast flat interior rectangle (mask=255, zero refraction, zero Fresnel)
            let margin = self.lut_margin as usize;
            let max_hx = (hw.saturating_sub(1)) * 16;
            let max_hy = (hh.saturating_sub(1)) * 16;

            for y in margin..hu.saturating_sub(margin) {
                let hfy = (((y as isize) * 8 - 4).max(0) as usize).min(max_hy);
                let hy0 = hfy >> 4;
                let hy1 = (hy0 + 1).min(hh - 1);
                let wy = (hfy & 15) as u32;
                let iwy = 16 - wy;
                let row_h0 = hy0 * hw * 4;
                let row_h1 = hy1 * hw * 4;
                let row_full = y * wu * 4;

                for x in margin..wu.saturating_sub(margin) {
                    let hfx = (((x as isize) * 8 - 4).max(0) as usize).min(max_hx);
                    let hx0 = hfx >> 4;
                    let hx1 = (hx0 + 1).min(hw - 1);
                    let wx = (hfx & 15) as u32;
                    let iwx = 16 - wx;

                    let w00 = iwx * iwy;
                    let w10 = wx * iwy;
                    let w01 = iwx * wy;
                    let w11 = wx * wy;

                    let i00 = row_h0 + hx0 * 4;
                    let i10 = row_h0 + hx1 * 4;
                    let i01 = row_h1 + hx0 * 4;
                    let i11 = row_h1 + hx1 * 4;

                    let mut bb = (self.half_a[i00] as u32 * w00
                        + self.half_a[i10] as u32 * w10
                        + self.half_a[i01] as u32 * w01
                        + self.half_a[i11] as u32 * w11
                        + 128)
                        >> 8;
                    let mut bg = (self.half_a[i00 + 1] as u32 * w00
                        + self.half_a[i10 + 1] as u32 * w10
                        + self.half_a[i01 + 1] as u32 * w01
                        + self.half_a[i11 + 1] as u32 * w11
                        + 128)
                        >> 8;
                    let mut br = (self.half_a[i00 + 2] as u32 * w00
                        + self.half_a[i10 + 2] as u32 * w10
                        + self.half_a[i01 + 2] as u32 * w01
                        + self.half_a[i11 + 2] as u32 * w11
                        + 128)
                        >> 8;

                    let dst = row_full + x * 4;
                    if blur_weight < 256 {
                        let iw = 256 - blur_weight;
                        bb = (bb * blur_weight + raw_src[dst] as u32 * iw) >> 8;
                        bg = (bg * blur_weight + raw_src[dst + 1] as u32 * iw) >> 8;
                        br = (br * blur_weight + raw_src[dst + 2] as u32 * iw) >> 8;
                    }

                    // Saturation + neutral smoky tint
                    let luma = ((54 * br + 183 * bg + 19 * bb) >> 8) as i32;
                    let sr = (luma + (((br as i32 - luma) * sat_fp) >> 8)).clamp(0, 255) as u32;
                    let sg = (luma + (((bg as i32 - luma) * sat_fp) >> 8)).clamp(0, 255) as u32;
                    let sb = (luma + (((bb as i32 - luma) * sat_fp) >> 8)).clamp(0, 255) as u32;

                    out_bgra[dst] = ((sb * inv_tint_a + tint_b * tint_a) >> 8) as u8;
                    out_bgra[dst + 1] = ((sg * inv_tint_a + tint_g * tint_a) >> 8) as u8;
                    out_bgra[dst + 2] = ((sr * inv_tint_a + tint_r * tint_a) >> 8) as u8;
                    out_bgra[dst + 3] = 255;
                }
            }

            // Step 2B: Sparse outer bevel ring (AA rounded mask + Snell bending + RGB dispersion + Fresnel)
            for e in &self.bevel_lut {
                let dst = (e.dst_idx as usize) * 4;
                if e.mask == 0 {
                    out_bgra[dst] = 0;
                    out_bgra[dst + 1] = 0;
                    out_bgra[dst + 2] = 0;
                    out_bgra[dst + 3] = 0;
                    continue;
                }

                let (mut bb, mut bg, mut br) = sample_half_bilinear(
                    &self.half_a,
                    hw,
                    hh,
                    e.blur_fx as usize,
                    e.blur_fy as usize,
                );

                // Blend with unblurred displaced tap at low blur settings OR along the curved bevel rim
                let eff_blur_w = (blur_weight * (255 - e.sharp_mix as u32)) >> 8;
                if eff_blur_w < 256 {
                    let si = (e.sharp_idx as usize) * 4;
                    let iw = 256 - eff_blur_w;
                    bb = (bb * eff_blur_w + raw_src[si] as u32 * iw) >> 8;
                    bg = (bg * eff_blur_w + raw_src[si + 1] as u32 * iw) >> 8;
                    br = (br * eff_blur_w + raw_src[si + 2] as u32 * iw) >> 8;
                }

                if e.chroma_mix > 0 {
                    let cm = e.chroma_mix as u32;
                    let icm = 255 - cm;
                    let ri = (e.r_idx as usize) * 4;
                    let bi = (e.b_idx as usize) * 4;
                    br = (br * icm + raw_src[ri + 2] as u32 * cm) / 255;
                    bb = (bb * icm + raw_src[bi] as u32 * cm) / 255;
                }

                let luma = ((54 * br + 183 * bg + 19 * bb) >> 8) as i32;
                let sr = (luma + (((br as i32 - luma) * sat_fp) >> 8)).clamp(0, 255) as u32;
                let sg = (luma + (((bg as i32 - luma) * sat_fp) >> 8)).clamp(0, 255) as u32;
                let sb = (luma + (((bb as i32 - luma) * sat_fp) >> 8)).clamp(0, 255) as u32;

                let gr = (((sr * inv_tint_a + tint_r * tint_a) >> 8) + e.add_r as u32).min(255);
                let gg = (((sg * inv_tint_a + tint_g * tint_a) >> 8) + e.add_g as u32).min(255);
                let gb = (((sb * inv_tint_a + tint_b * tint_a) >> 8) + e.add_b as u32).min(255);

                // Premultiply by anti-aliased corner mask
                let m = e.mask as u32;
                if m == 255 {
                    out_bgra[dst] = gb as u8;
                    out_bgra[dst + 1] = gg as u8;
                    out_bgra[dst + 2] = gr as u8;
                    out_bgra[dst + 3] = 255;
                } else {
                    out_bgra[dst] = ((gb * m + 127) / 255) as u8;
                    out_bgra[dst + 1] = ((gg * m + 127) / 255) as u8;
                    out_bgra[dst + 2] = ((gr * m + 127) / 255) as u8;
                    out_bgra[dst + 3] = m as u8;
                }
            }

            self.last_params.copy_from_slice(params_bytes);
            if self.cached_bgra.len() != need_bytes {
                self.cached_bgra.resize(need_bytes, 0);
            }
            self.cached_bgra.copy_from_slice(&out_bgra[..need_bytes]);
            self.cache_valid = true;
            true
        }
    }
}

impl Drop for LiquidGlassFx {
    fn drop(&mut self) {
        self.release_size_resources();
    }
}

#[inline]
fn sd_round_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let out = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    qx.max(qy).min(0.0) + out - r
}

#[inline]
fn sd_round_box_grad(px: f32, py: f32, bx: f32, by: f32, r: f32) -> (f32, f32) {
    let sx = if px >= 0.0 { 1.0 } else { -1.0 };
    let sy = if py >= 0.0 { 1.0 } else { -1.0 };
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    if qx > 0.0 && qy > 0.0 {
        let len = (qx * qx + qy * qy).sqrt().max(1e-5);
        return (sx * qx / len, sy * qy / len);
    }
    if qx > qy {
        (sx, 0.0)
    } else {
        (0.0, sy)
    }
}

#[inline]
fn sample_half_bilinear(buf: &[u8], hw: usize, hh: usize, fx: usize, fy: usize) -> (u32, u32, u32) {
    let hx0 = (fx >> 4).min(hw - 1);
    let hx1 = (hx0 + 1).min(hw - 1);
    let hy0 = (fy >> 4).min(hh - 1);
    let hy1 = (hy0 + 1).min(hh - 1);
    let wx = (fx & 15) as u32;
    let wy = (fy & 15) as u32;
    let iwx = 16 - wx;
    let iwy = 16 - wy;

    let w00 = iwx * iwy;
    let w10 = wx * iwy;
    let w01 = iwx * wy;
    let w11 = wx * wy;

    let i00 = (hy0 * hw + hx0) * 4;
    let i10 = (hy0 * hw + hx1) * 4;
    let i01 = (hy1 * hw + hx0) * 4;
    let i11 = (hy1 * hw + hx1) * 4;

    let b = (buf[i00] as u32 * w00
        + buf[i10] as u32 * w10
        + buf[i01] as u32 * w01
        + buf[i11] as u32 * w11
        + 128)
        >> 8;
    let g = (buf[i00 + 1] as u32 * w00
        + buf[i10 + 1] as u32 * w10
        + buf[i01 + 1] as u32 * w01
        + buf[i11 + 1] as u32 * w11
        + 128)
        >> 8;
    let r = (buf[i00 + 2] as u32 * w00
        + buf[i10 + 2] as u32 * w10
        + buf[i01 + 2] as u32 * w01
        + buf[i11 + 2] as u32 * w11
        + 128)
        >> 8;
    (b, g, r)
}

fn downsample_2x2(src: &[u8], sw: usize, sh: usize, dst: &mut [u8], dw: usize, dh: usize) {
    for y in 0..dh {
        let sy0 = (y * 2).min(sh - 1);
        let sy1 = (sy0 + 1).min(sh - 1);
        let r0 = sy0 * sw * 4;
        let r1 = sy1 * sw * 4;
        let dr = y * dw * 4;
        for x in 0..dw {
            let sx0 = (x * 2).min(sw - 1);
            let sx1 = (sx0 + 1).min(sw - 1);
            let i00 = r0 + sx0 * 4;
            let i10 = r0 + sx1 * 4;
            let i01 = r1 + sx0 * 4;
            let i11 = r1 + sx1 * 4;
            let di = dr + x * 4;
            dst[di] = ((src[i00] as u32 + src[i10] as u32 + src[i01] as u32 + src[i11] as u32 + 2)
                >> 2) as u8;
            dst[di + 1] = ((src[i00 + 1] as u32
                + src[i10 + 1] as u32
                + src[i01 + 1] as u32
                + src[i11 + 1] as u32
                + 2)
                >> 2) as u8;
            dst[di + 2] = ((src[i00 + 2] as u32
                + src[i10 + 2] as u32
                + src[i01 + 2] as u32
                + src[i11 + 2] as u32
                + 2)
                >> 2) as u8;
            dst[di + 3] = 255;
        }
    }
}

/// Strictly O(1)-per-pixel sliding-accumulator horizontal box blur.
fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let diam = (r * 2 + 1) as u32;
    let half = diam / 2;
    for y in 0..h {
        let row = y * w * 4;
        let mut sb = src[row] as u32 * (r as u32 + 1);
        let mut sg = src[row + 1] as u32 * (r as u32 + 1);
        let mut sr = src[row + 2] as u32 * (r as u32 + 1);
        for ix in 1..=r {
            let p = row + ix.min(w - 1) * 4;
            sb += src[p] as u32;
            sg += src[p + 1] as u32;
            sr += src[p + 2] as u32;
        }
        for x in 0..w {
            let d = row + x * 4;
            dst[d] = ((sb + half) / diam) as u8;
            dst[d + 1] = ((sg + half) / diam) as u8;
            dst[d + 2] = ((sr + half) / diam) as u8;
            dst[d + 3] = 255;

            let sub_x = x.saturating_sub(r);
            let add_x = (x + r + 1).min(w - 1);
            let ps = row + sub_x * 4;
            let pa = row + add_x * 4;
            sb = sb + src[pa] as u32 - src[ps] as u32;
            sg = sg + src[pa + 1] as u32 - src[ps + 1] as u32;
            sr = sr + src[pa + 2] as u32 - src[ps + 2] as u32;
        }
    }
}

/// Strictly O(1)-per-pixel sliding-accumulator vertical box blur.
fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let diam = (r * 2 + 1) as u32;
    let half = diam / 2;
    let stride = w * 4;
    for x in 0..w {
        let col_off = x * 4;
        let mut sb = src[col_off] as u32 * (r as u32 + 1);
        let mut sg = src[col_off + 1] as u32 * (r as u32 + 1);
        let mut sr = src[col_off + 2] as u32 * (r as u32 + 1);
        for iy in 1..=r {
            let p = iy.min(h - 1) * stride + col_off;
            sb += src[p] as u32;
            sg += src[p + 1] as u32;
            sr += src[p + 2] as u32;
        }
        for y in 0..h {
            let d = y * stride + col_off;
            dst[d] = ((sb + half) / diam) as u8;
            dst[d + 1] = ((sg + half) / diam) as u8;
            dst[d + 2] = ((sr + half) / diam) as u8;
            dst[d + 3] = 255;

            let sub_y = y.saturating_sub(r);
            let add_y = (y + r + 1).min(h - 1);
            let ps = sub_y * stride + col_off;
            let pa = add_y * stride + col_off;
            sb = sb + src[pa] as u32 - src[ps] as u32;
            sg = sg + src[pa + 1] as u32 - src[ps + 1] as u32;
            sr = sr + src[pa + 2] as u32 - src[ps + 2] as u32;
        }
    }
}
