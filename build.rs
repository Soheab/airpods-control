use std::env;
use std::fs;
use std::path::PathBuf;

#[path = "src/icon_art.rs"]
mod icon_art;

fn main() {
    embed_git_commit();

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico_path = out_dir.join("podscontrol.ico");

    // 1. Draw the icon in every size
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    let ico_bytes = generate_ico();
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

/// Builds an `.ico` with every size Windows asks for, so none of them is scaled.
fn generate_ico() -> Vec<u8> {
    const SIZES: [u32; 7] = [16, 20, 24, 32, 48, 64, 256];
    let state = icon_art::IconState {
        battery: Some(80),
        charging: false,
        connected: true,
    };

    let mut ico = Vec::new();
    // ICONDIR: reserved, type 1 (icon), image count
    for v in [0u16, 1, SIZES.len() as u16] {
        ico.extend_from_slice(&v.to_le_bytes());
    }
    let mut images = Vec::new();
    for size in SIZES {
        let offset = (6 + 16 * SIZES.len() + images.len()) as u32;
        let dib = icon_dib(size, &icon_art::render_rgba(size, &state));
        // ICONDIRENTRY: width, height (0 means 256), colours, reserved, planes, bits, size, offset
        ico.extend_from_slice(&[size as u8, size as u8, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        images.extend_from_slice(&dib);
    }
    ico.extend_from_slice(&images);
    ico
}

/// BITMAPINFOHEADER, bottom-up BGRA rows and an empty AND mask.
fn icon_dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut dib = Vec::new();
    // The height covers both the colour rows and the mask.
    for v in [40, size, size * 2] {
        dib.extend_from_slice(&v.to_le_bytes());
    }
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    for v in [0, size * size * 4, 0, 0, 0, 0] {
        dib.extend_from_slice(&v.to_le_bytes());
    }
    for row in rgba.chunks_exact((size * 4) as usize).rev() {
        for px in row.as_chunks::<4>().0 {
            dib.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    // One bit per pixel, rows padded to four bytes
    let mask_len = size.div_ceil(32) * 4 * size;
    dib.resize(dib.len() + mask_len as usize, 0);
    dib
}
