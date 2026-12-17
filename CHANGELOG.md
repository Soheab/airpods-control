# Changelog

All notable changes to PodsControl are documented here.

## [0.2.0] - 2026-12-17

### Added
- **Controls** tab with AirPods settings over an AAP bridge: noise control, Adaptive noise level, press-and-hold modes, press speed and duration, Conversation Awareness, Personalized Volume, noise control with one AirPod, on-device ear detection, volume swipe, case sounds, microphone side, and firmware info. Changed settings are re-applied on every connect. The tab only appears while a bridge is connected.
- **Check for Updates** in the tray menu, an **Updates** card in Settings, an update check at launch and every 12 hours, and `update.ps1` for one-step updates (also included in the release ZIP).
- Settings shows the commit the app was built from, with a link to it on GitHub.
- `uninstall.ps1` is included in the release ZIP and `setup.ps1` installs, and uninstalls the copy it sits next to.
- Icon and version information in the executable on every toolchain.
- CI workflow running `cargo fmt`, `clippy`, and tests on pushes and pull requests.

### Fixed
- The noise control card overlapped the Ear Detection and Case Sheet tiles and couldn't be clicked; it moved to the Controls tab.
- Nearby AirPods of the same model no longer pause your media or open the case popup. BLE readings are tied to the pair connected to this PC.
- **Launch at Login** no longer registers an executable in a temp folder (for example when run straight from the ZIP), which made the app disappear after Windows cleaned the folder, or a development build in a Cargo `target` folder.
- `uninstall.ps1` only removes the files PodsControl installed, instead of the whole installation folder, and also stops the ZIP's `PodsControl-windows-x64.exe`.
- `update.ps1` no longer reinstalls and restarts when the installed copy is already the latest release.
- The window fits each tab instead of leaving empty space below shorter tabs.
- Volume, Play/Pause and Mute are inactive while the AirPods aren't connected.
- The remove-to-pause delay now fires even when no further Bluetooth packet arrives.
- Memory-safety fixes in the MagicAAP bridge (misaligned buffer, cancelled I/O).
- The tray icon comes back after Explorer restarts.
- Bluetooth scanning restarts by itself after Bluetooth is turned off and on, or the PC wakes from sleep.
- Settings are no longer all reset when the config file is missing a field; an unreadable config is kept as `config.json.bak`.
- The minimum signal strength setting now takes effect below -68 dBm.
- Two launches at once can no longer start two copies.
- Notifications show as PodsControl instead of Windows PowerShell.
- With an AAP bridge, ear detection maps to the correct bud, the case battery stays visible, and ducked volume is restored if the bridge disconnects.

### Removed
- The automatic elevated launch of `pods-hci-proxy.exe` and the helper-script actions, which referenced files not in this repository and could trigger antivirus heuristics.
- Unused `nusb` and `futures-lite` dependencies.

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
