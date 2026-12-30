//! The PodsControl icon: white earbuds and a battery bar on a blue tile.
//!
//! Shared by `build.rs` (the icon inside the executable) and `icon_gen` (the live tray and
//! taskbar icons), so both always match. `docs/logo.svg` draws the same shapes. All
//! coordinates are on a 32 x 32 grid.

type Rgb = [f32; 3];

pub struct IconState {
    /// Fill of the battery bar, `None` for an empty track.
    pub battery: Option<u8>,
    pub charging: bool,
    /// Blue tile when connected, slate when not.
    pub connected: bool,
}

/// Renders the icon as top-down RGBA rows with straight (not premultiplied) alpha.
pub fn render_rgba(size: u32, state: &IconState) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let step = 32.0 / (size * SAMPLES) as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut sum = [0.0_f32; 3];
            let mut hits = 0.0_f32;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = ((px * SAMPLES + sx) as f32 + 0.5) * step;
                    let y = ((py * SAMPLES + sy) as f32 + 0.5) * step;
                    if let Some(c) = sample(x, y, state) {
                        for i in 0..3 {
                            sum[i] += c[i];
                        }
                        hits += 1.0;
                    }
                }
            }
            for channel in sum {
                out.push((channel / hits.max(1.0)).round() as u8);
            }
            out.push((hits * 255.0 / (SAMPLES * SAMPLES) as f32).round() as u8);
        }
    }
    out
}

fn sample(x: f32, y: f32, state: &IconState) -> Option<Rgb> {
    let tile = rounded_box(x - 16.0, y - 16.0, 15.0, 8.0);
    if tile > 0.0 {
        return None;
    }
    let (top, bottom, track, pod): (Rgb, Rgb, Rgb, Rgb) = if state.connected {
        (
            [74.0, 168.0, 255.0],
            [28.0, 62.0, 214.0],
            [18.0, 38.0, 132.0],
            [255.0, 255.0, 255.0],
        )
    } else {
        (
            [96.0, 106.0, 126.0],
            [44.0, 50.0, 66.0],
            [26.0, 30.0, 42.0],
            [196.0, 204.0, 218.0],
        )
    };

    // Battery bar
    const BAR: (f32, f32, f32, f32) = (7.5, 24.5, 26.0, 1.9);
    let (x0, x1, by, br) = BAR;
    if capsule(x, y, x0, by, x1, by, br) <= 0.0 {
        if let Some(pct) = state.battery {
            let end = x0 + (x1 - x0) * pct.min(100) as f32 / 100.0;
            if capsule(x, y, x0, by, end, by, br) <= 0.0 {
                return Some(battery_color(pct, state.charging));
            }
        }
        return Some(track);
    }

    // The right earbud mirrors the left one.
    let mx = if x > 16.0 { 32.0 - x } else { x };
    let bud = (hypot(mx - 9.9, y - 9.8) - 4.4).min(capsule(mx, y, 7.4, 10.5, 7.4, 19.6, 1.9));
    if bud <= 0.0 {
        return Some(pod);
    }
    // Silicone tip, a shade darker and set off by a thin gap
    if bud > 0.55 && capsule(mx, y, 11.0, 11.0, 13.2, 12.6, 2.3) <= 0.0 {
        return Some(mix(pod, bottom, 0.28));
    }

    let t = (y / 32.0).clamp(0.0, 1.0);
    let mut c = mix(top, bottom, t);
    if tile > -0.9 {
        // Light rim, fading towards the bottom
        c = mix(c, [255.0; 3], 0.38 * (1.0 - t));
    }
    Some(c)
}

fn battery_color(pct: u8, charging: bool) -> Rgb {
    if charging {
        [90.0, 240.0, 170.0]
    } else if pct <= 20 {
        [255.0, 69.0, 58.0]
    } else if pct <= 35 {
        [255.0, 214.0, 10.0]
    } else {
        [52.0, 222.0, 98.0]
    }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

pub fn hypot(dx: f32, dy: f32) -> f32 {
    (dx * dx + dy * dy).sqrt()
}

/// Signed distance to a square with half size `half` and corner radius `r`.
fn rounded_box(px: f32, py: f32, half: f32, r: f32) -> f32 {
    let qx = px.abs() - (half - r);
    let qy = py.abs() - (half - r);
    hypot(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// Signed distance to a line from `a` to `b` with round ends of radius `r`.
fn capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let (pax, pay, bax, bay) = (px - ax, py - ay, bx - ax, by - ay);
    let len2 = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / len2).clamp(0.0, 1.0);
    hypot(pax - bax * h, pay - bay * h) - r
}
