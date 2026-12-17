//! Update checks against the project's GitHub releases.
//!
//! The check runs on a background thread, reads `releases/latest` from the GitHub API,
//! and compares its tag with this build's version. Installing is left to `update.ps1`,
//! which the user starts from the tray menu in a visible PowerShell window.

use std::sync::mpsc::Sender;
use windows::core::{h, HSTRING};
use windows::Foundation::Uri;
use windows::Web::Http::HttpClient;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const REPO: &str = "Soheab/airpods-control";
pub const RELEASES_URL: &str = "https://github.com/Soheab/airpods-control/releases/latest";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Full hash of the commit this build was made from, when it was built from a git checkout.
pub const BUILD_COMMIT: Option<&str> = option_env!("PODS_GIT_COMMIT");

/// Short form of `BUILD_COMMIT` for display.
pub fn build_commit_short() -> Option<&'static str> {
    BUILD_COMMIT.map(|c| &c[..c.len().min(7)])
}

/// The build's commit on GitHub.
pub fn build_commit_url() -> Option<String> {
    BUILD_COMMIT.map(|c| format!("https://github.com/{REPO}/commit/{c}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate,
    Available(String),
    Failed,
}

/// Starts a background update check. `user_initiated` is passed back with the result so the
/// caller can decide whether to tell the user about an "up to date" or failed check.
pub fn check_in_background(
    tx: Sender<(UpdateStatus, bool)>,
    notify_hwnd: isize,
    wake_msg: u32,
    user_initiated: bool,
) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let status = match fetch_latest_tag() {
            Some(tag) if is_newer(&tag, CURRENT_VERSION) => UpdateStatus::Available(tag),
            Some(_) => UpdateStatus::UpToDate,
            None => UpdateStatus::Failed,
        };
        let _ = tx.send((status, user_initiated));
        unsafe {
            let _ = PostMessageW(HWND(notify_hwnd as *mut _), wake_msg, WPARAM(0), LPARAM(0));
        }
    });
}

fn fetch_latest_tag() -> Option<String> {
    let client = HttpClient::new().ok()?;
    // The GitHub API rejects requests without a User-Agent.
    let _ = client
        .DefaultRequestHeaders()
        .ok()?
        .UserAgent()
        .ok()?
        .TryParseAdd(h!("PodsControl-UpdateCheck"));
    let uri = Uri::CreateUri(&HSTRING::from(format!(
        "https://api.github.com/repos/{REPO}/releases/latest"
    )))
    .ok()?;
    let body = client.GetStringAsync(&uri).ok()?.get().ok()?;
    let json: serde_json::Value = serde_json::from_str(&body.to_string()).ok()?;
    json.get("tag_name")?.as_str().map(str::to_owned)
}

fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next().flatten().unwrap_or(0);
    let patch = parts.next().flatten().unwrap_or(0);
    Some((major, minor, patch))
}

/// True when `candidate` is a strictly newer `major.minor.patch` than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("v0.1.1", "0.1.1"));
        assert!(!is_newer("v0.1.0", "0.1.1"));
        assert!(!is_newer("nightly", "0.1.1"));
    }
}
