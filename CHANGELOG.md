# Changelog

All notable changes to PodsControl are documented here.

## [0.1.0] - 2026-12-06

### Added
- Native Win32 + Direct2D (software AVX2) + DirectWrite UI (~620 KB single executable, ~4 to 7 MB Working Set RAM, ~0% idle CPU).
- Passive Apple Continuity BLE (`0x004C`/`0x07`) parser supporting AirPods 1-4, AirPods Pro 1/2 (Lightning & USB-C), AirPods Max, and Beats.
- Live Left, Right, and Case battery rings with charging and In-Ear / Out-of-Ear indicators.
- Automatic In-Ear Detection media pause/resume (via Windows GSMTC) with:
  - **Single AirPod Mode** (off by default)
  - **Stay Paused if Manual** (on by default)
  - **Remove-to-Pause Delay** (`Instant` to `3.0s`)
- **Audio** tab with live-synced AirPods volume slider, Mute/Unmute, Play/Pause, and one-click audio output switching.
- **Auto-Route Audio** to switch between PC speakers and AirPods on ear detection.
- Draggable iOS-style **Continuity Case Popup** when opening the AirPods case.
- Quick Play/Pause and Mute/Unmute controls in both the **System Tray** right-click menu and **Taskbar** System Menu.
- Low-battery Windows toast notifications, global hotkeys (`Ctrl+Alt+A`, `Ctrl+Alt+C`), and Launch at Login support.
- Closest-model BLE locking so other AirPods in the house don't interfere.
- One-click `setup.ps1` installer (using `LLVM-MinGW` + Rust `gnullvm`) and GitHub Actions release workflow.
