//! 4×4 Supersampled Anti-Aliased Win32 `HICON` Generator (Zero External Crates, Razor-Sharp Taskbar Tray Icon).
//!
//! Uses signed-distance-field (SDF) subpixel sampling to render crisp Apple AirPods Pro silhouettes
//! and a glowing color-coded battery pill directly into a 32×32 ARGB Win32 icon.

use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Renders a 4×4 supersampled 32×32 ARGB Win32 `HICON` for the system tray.
pub fn create_tray_hicon(battery: Option<u8>, connected: bool, charging: bool) -> Option<HICON> {
    create_sized_hicon(32, battery, connected, charging)
}

/// Renders a crisp 64×64 ARGB Win32 `HICON` for the Windows Taskbar & Alt+Tab switcher.
pub fn create_taskbar_hicon(battery: Option<u8>, connected: bool, charging: bool) -> Option<HICON> {
    create_sized_hicon(64, battery, connected, charging)
}

fn create_sized_hicon(
    size: i32,
    battery: Option<u8>,
    connected: bool,
    charging: bool,
) -> Option<HICON> {
    let mut bgra = vec![0u8; (size * size * 4) as usize];
    let inv_scale = 32.0 / (size as f32);

    // Pod color (crisp white when connected, cool silver-slate on standby)
    let pod_rgb: (f32, f32, f32) = if connected {
        (248.0, 251.0, 255.0)
    } else {
        (145.0, 156, 178)
            .into_f32()
    };

    let bar_rgb: Option<(f32, f32, f32)> = battery.map(|pct| {
        if charging {
            (50.0, 215.0, 145.0)
        } else if pct <= 20 {
            (255.0, 69.0, 58.0) // Apple Red
        } else if pct <= 35 {
            (255.0, 214.0, 10.0) // Apple Amber
        } else {
            (48.0, 209.0, 88.0) // Apple Green
        }
    });

    let fill_max_x = battery
        .map(|pct| 5.5 + (pct.min(100) as f32 / 100.0) * 21.0)
        .unwrap_or(5.5);

    // 4x4 subpixel supersampling for silky anti-aliased curves at any icon size
    for py in 0..size {
        for px in 0..size {
            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut acc_a = 0.0_f32;

            for sy in 0..4 {
                for sx in 0..4 {
                    let x = (px as f32 + (sx as f32 + 0.5) * 0.25) * inv_scale;
                    let y = (py as f32 + (sy as f32 + 0.5) * 0.25) * inv_scale;

                    let ( mut r, mut g, mut b, mut a ) = (0.0, 0.0, 0.0, 0.0);

                    // 1. Rounded squircle dark-glass badge (center 16,16, half-size 14.5, radius 7.0)
                    let d_bg = sdf_rounded_box(x - 16.0, y - 16.0, 14.5, 14.5, 7.2);
                    if d_bg <= 0.0 {
                        // Subtle top-to-bottom gradient + glass border
                        let t = (y / 32.0).clamp(0.0, 1.0);
                        r = 34.0 * (1.0 - t) + 16.0 * t;
                        g = 40.0 * (1.0 - t) + 20.0 * t;
                        b = 56.0 * (1.0 - t) + 30.0 * t;
                        a = 242.0;

                        if d_bg > -1.1 {
                            let rim = (1.0 - t * 0.65) * 0.45;
                            r = r * (1.0 - rim) + 220.0 * rim;
                            g = g * (1.0 - rim) + 235.0 * rim;
                            b = b * (1.0 - rim) + 255.0 * rim;
                        }
                    }

                    // 2. Left AirPod Pro silhouette (head + angled stem)
                    let d_l_head = hypot(x - 11.2, y - 10.2) - 4.2;
                    let d_l_tip = hypot(x - 14.0, y - 10.6) - 2.3;
                    let d_l_stem = sdf_capsule(x, y, 8.6, 10.8, 7.6, 19.6, 1.55);
                    let d_left = d_l_head.min(d_l_tip).min(d_l_stem);

                    // 3. Right AirPod Pro silhouette (mirrored)
                    let d_r_head = hypot(x - 20.8, y - 10.2) - 4.2;
                    let d_r_tip = hypot(x - 18.0, y - 10.6) - 2.3;
                    let d_r_stem = sdf_capsule(x, y, 23.4, 10.8, 24.4, 19.6, 1.55);
                    let d_right = d_r_head.min(d_r_tip).min(d_r_stem);

                    let d_pods = d_left.min(d_right);
                    if d_pods <= 0.0 {
                        r = pod_rgb.0;
                        g = pod_rgb.1;
                        b = pod_rgb.2;
                        a = 255.0;

                        // Acoustic black speaker dot
                        let d_vent = hypot(x - 12.0, y - 10.0)
                            .min(hypot(x - 20.0, y - 10.0))
                            - 1.05;
                        if d_vent <= 0.0 {
                            r = 24.0;
                            g = 28.0;
                            b = 38.0;
                        }
                    }

                    // 4. Bottom Battery Capsule Track (x: 5.5..26.5, y: 24.8, r: 1.8)
                    let d_track = sdf_capsule(x, y, 6.5, 25.0, 25.5, 25.0, 1.75);
                    if d_track <= 0.0 {
                        r = 52.0;
                        g = 60.0;
                        b = 78.0;
                        a = 255.0;

                        if let Some(fill_col) = bar_rgb {
                            let end_x = fill_max_x.max(7.2);
                            let d_fill = sdf_capsule(x, y, 6.5, 25.0, end_x, 25.0, 1.75);
                            if d_fill <= 0.0 {
                                r = fill_col.0;
                                g = fill_col.1;
                                b = fill_col.2;
                            }
                        }
                    }

                    // Premultiply sample
                    let alpha_norm = a / 255.0;
                    acc_r += r * alpha_norm;
                    acc_g += g * alpha_norm;
                    acc_b += b * alpha_norm;
                    acc_a += a;
                }
            }

            let idx = ((py * size + px) * 4) as usize;
            bgra[idx] = (acc_b / 16.0).round().clamp(0.0, 255.0) as u8;
            bgra[idx + 1] = (acc_g / 16.0).round().clamp(0.0, 255.0) as u8;
            bgra[idx + 2] = (acc_r / 16.0).round().clamp(0.0, 255.0) as u8;
            bgra[idx + 3] = (acc_a / 16.0).round().clamp(0.0, 255.0) as u8;
        }
    }

    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size, // Top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let hdc = GetDC(None);
        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm_color =
            CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()?;
        ReleaseDC(None, hdc);

        if bits_ptr.is_null() {
            let _ = DeleteObject(hbm_color);
            return None;
        }

        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits_ptr as *mut u8, bgra.len());

        let mask_bytes = vec![0u8; ((size * size) / 8) as usize];
        let hbm_mask = CreateBitmap(size, size, 1, 1, Some(mask_bytes.as_ptr() as *const _));

        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };

        let hicon = CreateIconIndirect(&icon_info).ok();
        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        hicon
    }
}

trait TupleToF32 {
    fn into_f32(self) -> (f32, f32, f32);
}
impl TupleToF32 for (f32, i32, i32) {
    fn into_f32(self) -> (f32, f32, f32) {
        (self.0, self.1 as f32, self.2 as f32)
    }
}

#[inline]
fn hypot(dx: f32, dy: f32) -> f32 {
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn sdf_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - (bx - r);
    let qy = py.abs() - (by - r);
    hypot(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

#[inline]
fn sdf_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay)).clamp(0.0, 1.0);
    hypot(pax - bax * h, pay - bay * h) - r
}
