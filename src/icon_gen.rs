//! Win32 `HICON`s made at runtime: the tray and taskbar icon (see `icon_art`) with the live
//! battery level, and the media buttons on the taskbar thumbnail.

use crate::icon_art::{hypot, render_rgba, IconState};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Renders the 32×32 `HICON` for the system tray.
pub fn create_tray_hicon(battery: Option<u8>, connected: bool, charging: bool) -> Option<HICON> {
    create_sized_hicon(32, battery, connected, charging)
}

/// Renders the 64×64 `HICON` for the taskbar and Alt+Tab switcher.
pub fn create_taskbar_hicon(battery: Option<u8>, connected: bool, charging: bool) -> Option<HICON> {
    create_sized_hicon(64, battery, connected, charging)
}

fn create_sized_hicon(
    size: i32,
    battery: Option<u8>,
    connected: bool,
    charging: bool,
) -> Option<HICON> {
    let state = IconState {
        battery,
        charging,
        connected,
    };
    // Windows wants premultiplied BGRA.
    let mut bgra = render_rgba(size as u32, &state);
    for px in bgra.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        let mul = |c: u8| ((c as u32 * a + 127) / 255) as u8;
        (px[0], px[1], px[2]) = (mul(px[2]), mul(px[1]), mul(px[0]));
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
        let hbm_color = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()?;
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

#[inline]
fn sdf_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - (bx - r);
    let qy = py.abs() - (by - r);
    hypot(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaIcon {
    Prev,
    Play,
    Pause,
    Next,
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn sdf_triangle(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
    let e0x = bx - ax;
    let e0y = by - ay;
    let e1x = cx - bx;
    let e1y = cy - by;
    let e2x = ax - cx;
    let e2y = ay - cy;

    let v0x = px - ax;
    let v0y = py - ay;
    let v1x = px - bx;
    let v1y = py - by;
    let v2x = px - cx;
    let v2y = py - cy;

    let t0 = ((v0x * e0x + v0y * e0y) / (e0x * e0x + e0y * e0y)).clamp(0.0, 1.0);
    let t1 = ((v1x * e1x + v1y * e1y) / (e1x * e1x + e1y * e1y)).clamp(0.0, 1.0);
    let t2 = ((v2x * e2x + v2y * e2y) / (e2x * e2x + e2y * e2y)).clamp(0.0, 1.0);

    let d0 = hypot(v0x - e0x * t0, v0y - e0y * t0);
    let d1 = hypot(v1x - e1x * t1, v1y - e1y * t1);
    let d2 = hypot(v2x - e2x * t2, v2y - e2y * t2);
    let dist = d0.min(d1).min(d2);

    let c0 = e0x * v0y - e0y * v0x;
    let c1 = e1x * v1y - e1y * v1x;
    let c2 = e2x * v2y - e2y * v2x;
    let inside = (c0 >= 0.0 && c1 >= 0.0 && c2 >= 0.0) || (c0 <= 0.0 && c1 <= 0.0 && c2 <= 0.0);
    if inside {
        -dist
    } else {
        dist
    }
}

/// Generates a crisp 32×32 white anti-aliased `HICON` for Windows Taskbar Thumbnail Toolbar buttons.
pub fn create_media_thumb_hicon(kind: MediaIcon) -> Option<HICON> {
    let size: i32 = 32;
    let inv = 1.0 / (size as f32);
    let mut bgra = vec![0u8; (size * size * 4) as usize];

    for py in 0..size {
        for px in 0..size {
            let mut acc_a = 0.0f32;
            for sy in 0..2 {
                for sx in 0..2 {
                    let u = (px as f32 + (sx as f32 + 0.5) * 0.5) * inv * 2.0 - 1.0;
                    let v = (py as f32 + (sy as f32 + 0.5) * 0.5) * inv * 2.0 - 1.0;

                    let d = match kind {
                        MediaIcon::Play => sdf_triangle(u, v, -0.34, -0.52, -0.34, 0.52, 0.50, 0.0),
                        MediaIcon::Pause => {
                            let l = sdf_rounded_box(u + 0.25, v, 0.14, 0.50, 0.05);
                            let r = sdf_rounded_box(u - 0.25, v, 0.14, 0.50, 0.05);
                            l.min(r)
                        }
                        MediaIcon::Next => {
                            let tri = sdf_triangle(u, v, -0.46, -0.46, -0.46, 0.46, 0.22, 0.0);
                            let bar = sdf_rounded_box(u - 0.36, v, 0.09, 0.46, 0.04);
                            tri.min(bar)
                        }
                        MediaIcon::Prev => {
                            let tri = sdf_triangle(u, v, 0.46, -0.46, 0.46, 0.46, -0.22, 0.0);
                            let bar = sdf_rounded_box(u + 0.36, v, 0.09, 0.46, 0.04);
                            tri.min(bar)
                        }
                    };
                    let aa = (0.5 - d / (2.0 * inv)).clamp(0.0, 1.0);
                    acc_a += aa;
                }
            }
            let a = ((acc_a * 0.25) * 245.0).round().clamp(0.0, 255.0) as u8;
            let idx = ((py * size + px) * 4) as usize;
            // Premultiplied white BGRA
            bgra[idx] = a;
            bgra[idx + 1] = a;
            bgra[idx + 2] = a;
            bgra[idx + 3] = a;
        }
    }

    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let hdc = GetDC(None);
        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm_color = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()?;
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
