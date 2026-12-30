//! Win32 `HICON`s made at runtime: the tray and taskbar icon (see `icon_art`) with the live
//! battery level.

use crate::icon_art::{render_rgba, IconState};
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
