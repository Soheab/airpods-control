use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    embed_git_commit();

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico_path = out_dir.join("podscontrol.ico");

    // 1. Generate crisp 64x64 4x4 supersampled 32-bit ARGB .ico file
    let ico_bytes = generate_ico_64x64();
    fs::write(&ico_path, &ico_bytes).expect("write podscontrol.ico");

    // 2. Embed the icon (resource ID 1, used by LoadIconW) and version information.
    //    winresource picks rc.exe on MSVC and windres on GNU toolchains.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id(ico_path.to_str().expect("utf-8 OUT_DIR"), "1")
            .set("ProductName", "PodsControl")
            .set("FileDescription", "PodsControl")
            .set("OriginalFilename", "airpods-control.exe")
            .set("LegalCopyright", "MIT License");
        if let Err(err) = res.compile() {
            println!("cargo:warning=Could not embed Windows resources: {err}");
        }
    }
}

fn git(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (!s.is_empty()).then_some(s)
}

/// Exposes the commit being built as `PODS_GIT_COMMIT`, so Settings can link to it.
/// Builds outside a git checkout simply have no commit to show.
fn embed_git_commit() {
    // Rebuild when HEAD moves: a new commit, or a checkout of another branch.
    for path in ["HEAD", "packed-refs"] {
        if let Some(p) = git(&["rev-parse", "--git-path", path]) {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        if let Some(p) = git(&["rev-parse", "--git-path", &r]) {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    // CI sets GITHUB_SHA; prefer it when present.
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    let commit = env::var("GITHUB_SHA")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| git(&["rev-parse", "HEAD"]));
    if let Some(commit) = commit {
        println!("cargo:rustc-env=PODS_GIT_COMMIT={commit}");
    }
}

fn generate_ico_64x64() -> Vec<u8> {
    const SIZE: i32 = 64;
    let inv_scale = 32.0 / (SIZE as f32);

    // Bottom-up 32-bit BGRA pixel data (ICO BMP format requires bottom-up rows!)
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];

    for py in 0..SIZE {
        for px in 0..SIZE {
            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut acc_a = 0.0_f32;

            for sy in 0..4 {
                for sx in 0..4 {
                    let x = (px as f32 + (sx as f32 + 0.5) * 0.25) * inv_scale;
                    let y = (py as f32 + (sy as f32 + 0.5) * 0.25) * inv_scale;

                    let (mut r, mut g, mut b, mut a) = (0.0, 0.0, 0.0, 0.0);

                    // Squircle dark liquid-glass badge
                    let d_bg = sdf_rounded_box(x - 16.0, y - 16.0, 14.5, 14.5, 7.2);
                    if d_bg <= 0.0 {
                        let t = (y / 32.0).clamp(0.0, 1.0);
                        r = 34.0 * (1.0 - t) + 14.0 * t;
                        g = 42.0 * (1.0 - t) + 18.0 * t;
                        b = 62.0 * (1.0 - t) + 32.0 * t;
                        a = 248.0;
                        if d_bg > -1.0 {
                            let rim = (1.0 - t * 0.65) * 0.52;
                            r = r * (1.0 - rim) + 225.0 * rim;
                            g = g * (1.0 - rim) + 238.0 * rim;
                            b = b * (1.0 - rim) + 255.0 * rim;
                        }
                    }

                    // Left & Right AirPods Pro silhouettes
                    let d_left = (hypot(x - 11.2, y - 10.2) - 4.2)
                        .min(hypot(x - 14.0, y - 10.6) - 2.3)
                        .min(sdf_capsule(x, y, 8.6, 10.8, 7.6, 19.6, 1.55));
                    let d_right = (hypot(x - 20.8, y - 10.2) - 4.2)
                        .min(hypot(x - 18.0, y - 10.6) - 2.3)
                        .min(sdf_capsule(x, y, 23.4, 10.8, 24.4, 19.6, 1.55));

                    if d_left.min(d_right) <= 0.0 {
                        r = 248.0;
                        g = 251.0;
                        b = 255.0;
                        a = 255.0;
                        if hypot(x - 12.0, y - 10.0).min(hypot(x - 20.0, y - 10.0)) <= 1.05 {
                            r = 24.0;
                            g = 28.0;
                            b = 38.0;
                        }
                    }

                    // Bottom Apple Green battery pill
                    if sdf_capsule(x, y, 6.5, 25.0, 25.5, 25.0, 1.75) <= 0.0 {
                        r = 48.0;
                        g = 209.0;
                        b = 88.0;
                        a = 255.0;
                    }

                    let an = a / 255.0;
                    acc_r += r * an;
                    acc_g += g * an;
                    acc_b += b * an;
                    acc_a += a;
                }
            }

            // Bottom-up row index for ICO DIB
            let dst_y = SIZE - 1 - py;
            let idx = ((dst_y * SIZE + px) * 4) as usize;
            let final_a = (acc_a / 16.0).round().clamp(0.0, 255.0);
            if final_a > 0.0 {
                let unmul = 255.0 / final_a;
                pixels[idx] = ((acc_b / 16.0) * unmul).round().clamp(0.0, 255.0) as u8;
                pixels[idx + 1] = ((acc_g / 16.0) * unmul).round().clamp(0.0, 255.0) as u8;
                pixels[idx + 2] = ((acc_r / 16.0) * unmul).round().clamp(0.0, 255.0) as u8;
                pixels[idx + 3] = final_a as u8;
            }
        }
    }

    // Build ICO header (6 bytes) + ICONDIRENTRY (16 bytes) + BITMAPINFOHEADER (40 bytes) + XOR pixels + AND mask
    let mask_size = ((SIZE * SIZE) / 8) as usize;
    let dib_size = 40 + pixels.len() + mask_size;
    let mut ico = Vec::with_capacity(22 + dib_size);

    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // Type = 1 (ICO)
    ico.extend_from_slice(&1u16.to_le_bytes()); // Count = 1

    // ICONDIRENTRY
    ico.push(SIZE as u8); // Width
    ico.push(SIZE as u8); // Height
    ico.push(0); // ColorCount
    ico.push(0); // Reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // Planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // BitCount
    ico.extend_from_slice(&(dib_size as u32).to_le_bytes()); // BytesInRes
    ico.extend_from_slice(&22u32.to_le_bytes()); // ImageOffset

    // BITMAPINFOHEADER (height = 2 * SIZE for XOR + AND mask)
    ico.extend_from_slice(&40u32.to_le_bytes());
    ico.extend_from_slice(&SIZE.to_le_bytes());
    ico.extend_from_slice(&(SIZE * 2).to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&32u16.to_le_bytes());
    ico.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    ico.extend_from_slice(&(pixels.len() as u32).to_le_bytes());
    ico.extend_from_slice(&0i32.to_le_bytes());
    ico.extend_from_slice(&0i32.to_le_bytes());
    ico.extend_from_slice(&0u32.to_le_bytes());
    ico.extend_from_slice(&0u32.to_le_bytes());

    ico.extend_from_slice(&pixels);
    ico.extend(std::iter::repeat_n(0u8, mask_size));
    ico
}

fn hypot(dx: f32, dy: f32) -> f32 {
    (dx * dx + dy * dy).sqrt()
}

fn sdf_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - (bx - r);
    let qy = py.abs() - (by - r);
    hypot(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn sdf_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay)).clamp(0.0, 1.0);
    hypot(pax - bax * h, pay - bay * h) - r
}
