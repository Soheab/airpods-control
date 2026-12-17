<p align="center">
  <img src="docs/banner.svg" alt="PodsControl banner" width="100%" />
</p>

# PodsControl

PodsControl is a native Windows 11 companion app for AirPods, written in Rust with Win32, Direct2D, and DirectWrite. It shows battery and charging status, controls Windows audio, and can pause media when you take an AirPod out.

Pair your AirPods in Windows Bluetooth settings for audio playback. PodsControl reads battery and ear detection updates from Bluetooth Low Energy (BLE) advertisements. The standard setup uses your existing Bluetooth adapter and drivers. [Windows Bluetooth pairing guide](https://support.microsoft.com/en-us/windows/pair-a-bluetooth-device-in-windows-2be7b51f-6ae9-b757-a3b9-95ee40c3e242)

The project was originally built with [Gemini](https://gemini.google.com/) and [Antigravity](https://antigravity.google/). It was tested on Windows 11 Pro 26H1 (build 28120.3542) with AirPods Pro 2 (USB-C) and a built-in MediaTek Bluetooth adapter.

## Why this exists

Windows can play audio through AirPods over Bluetooth. PodsControl adds the everyday controls you'd otherwise reach for your phone to use, including a quick battery check and automatic pause when you take an earbud out.

The app runs as a single native executable and can stay in the system tray for quick access to playback and audio output controls. The standard setup uses the Bluetooth drivers already installed on your PC. [Windows integration](src/win_integration.rs) · [Release workflow](.github/workflows/release.yml)

## Install on Windows 11

Download the Windows x64 ZIP, extract it to a folder you'll keep (not inside the ZIP or your Temp folder), and run `PodsControl-windows-x64.exe`. The ZIP includes the MIT license and third-party license notices. Bluetooth LE is required for battery and ear detection. [Download PodsControl](https://github.com/Soheab/airpods-control/releases/latest/download/PodsControl-windows-x64.zip) · [Release notes](https://github.com/Soheab/airpods-control/releases/latest) · [All releases](https://github.com/Soheab/airpods-control/releases)

### Update

Open **Settings** and use the **Updates** card, or right-click the tray icon and choose **Check for Updates**. The card also shows the commit your copy was built from, with a link to it on GitHub. When a newer release is available the entry changes to **Install Update**, which downloads it, replaces the executable, and restarts PodsControl in the tray. Your settings are kept. PodsControl also checks once at launch and shows a notification when an update is out.

You can also update from PowerShell at any time:

```powershell
irm https://raw.githubusercontent.com/Soheab/airpods-control/main/update.ps1 | iex
```

This updates `%LOCALAPPDATA%\PodsControl`. To update a copy somewhere else, run the `update.ps1` next to the executable, or pass `-InstallDir <folder>`. [Update script](update.ps1)

### Build and install from source

Run the following PowerShell commands on a 64-bit Windows 11 PC with Git and WinGet. [Git for Windows](https://gitforwindows.org/) · [WinGet setup](https://learn.microsoft.com/en-us/windows/package-manager/winget/) · [Setup script](setup.ps1)

```powershell
git clone https://github.com/Soheab/airpods-control.git
cd airpods-control
powershell -ExecutionPolicy Bypass -File .\setup.ps1
```

Setup installs Rust if needed and sets the default Rust toolchain. It uses MSVC when it detects Visual Studio C++ Build Tools, or installs and uses LLVM-MinGW (UCRT) otherwise. It builds and installs `airpods-control.exe` in `%LOCALAPPDATA%\PodsControl`, creates a Start Menu shortcut, registers launch at login, and starts the app minimized to the system tray. [Rustup](https://rustup.rs/) · [MSVC Build Tools](https://learn.microsoft.com/en-us/cpp/overview/acquire-msvc) · [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw)

Pass `-SkipStartup` to skip registering launch at login or `-NoLaunch` to skip starting the app after installation. To update a source install, pull the latest changes and rerun setup, or use the update steps above to switch to the latest release build.

### Build manually

From the repository directory, use the stable Rust MSVC toolchain and Visual Studio C++ Build Tools to run these PowerShell commands. [Rust setup on Windows](https://learn.microsoft.com/en-us/windows/dev-environment/rust/setup) · [Cargo documentation](https://doc.rust-lang.org/cargo/) · [Release workflow](.github/workflows/release.yml)

```powershell
cargo test
cargo build --release --bin airpods-control
.\target\release\airpods-control.exe
```

### Uninstall

Run the `uninstall.ps1` next to the executable. The release ZIP and `setup.ps1` installs both include it. [Uninstall script](uninstall.ps1)

```powershell
powershell -ExecutionPolicy Bypass -File .\uninstall.ps1
```

The script stops PodsControl and removes its Start Menu shortcut, login entry, the files it installed, and settings under `%APPDATA%\PodsControl`. Other files in the installation folder are kept. Run from the repository directory, it uninstalls `%LOCALAPPDATA%\PodsControl`; pass `-InstallDir <folder>` for a copy somewhere else.

## Features

- **Battery and charging** for the left and right earbuds and the case, with a case-opening popup and configurable low-battery notifications. [BLE scanner](src/ble_scanner.rs)
- **Automatic pause and resume** when you remove or reinsert an AirPod. Settings include a pause delay, **Single AirPod Mode** to pause only when both earbuds are out, and **Stay Paused if Manual**. [Ear detection logic](src/main.rs#L983)
- **Windows audio controls** for volume, mute, playback, and output switching. **Auto-Route Audio** can switch between AirPods and PC speakers based on ear detection. [Windows audio integration](src/win_integration.rs)
- **AirPods controls** in the **Controls** tab when an AAP bridge is connected (see below): noise control and the Adaptive noise level, which modes press and hold cycles between, press speed and duration, Conversation Awareness, Personalized Volume, noise control with one AirPod, on-device ear detection, volume swipe, case sounds, microphone side, and the firmware version. Only settings your model reports are shown. Settings you change are re-applied each time the AirPods connect, because Apple devices can reset them. [Controls tab](src/ui/controls.rs)
- **Global shortcuts** for toggling the window (`Ctrl+Alt+A`), switching audio output (`Ctrl+Alt+C`), and cycling noise control (`Ctrl+Alt+N`, with a bridge). [Shortcut registration](src/main.rs#L470)

| AirPods | Audio | Settings |
| --- | --- | --- |
| ![AirPods tab preview](docs/screenshots/airpods.svg) | ![Audio tab preview](docs/screenshots/audio.svg) | ![Settings tab preview](docs/screenshots/settings.svg) |

## Bluetooth compatibility

- **Recognized models** include AirPods 1–4 (including AirPods 4 with ANC), AirPods Pro 1 and 2, AirPods Max, Powerbeats Pro, Beats Fit Pro, and Beats Studio Buds. Available readings depend on the model and the data it broadcasts. [Model IDs](src/protocol.rs#L16)
- **Other people's AirPods** are ignored. Advertisements can't be tied to a specific pair, so PodsControl only picks up a pair while your AirPods are connected to this PC, then follows that pair by its address and battery levels. Ear detection only runs while connected.
- **Battery and ear detection** update when the earbuds broadcast new readings. BLE battery levels are reported in 10% steps. Open the lid with an earbud inside to refresh the case reading. PodsControl retains the last case reading after you close the lid. Ear detection can lag for the second earbud.
- **AirPods controls** (noise control, press and hold, and the other settings above) require an active Apple Accessory Protocol (AAP) connection. Windows doesn't let apps open the Bluetooth channel AAP uses, so a bridge is needed. The app can connect to an existing MagicAAP interface, a compatible local named-pipe bridge, or a configured serial bridge. Bridge software and setup are separate from the standard download and source install. [MagicAAP documentation](https://magicpods.app/magicaap/) · [AAP bridge source](src/aap_bridge.rs)
- **Spatial Audio** isn't available. Apple renders it on the iPhone, iPad or Mac using the AirPods' head tracking, and Windows has no way to do the same for other apps. Windows Sonic (Sound settings → your AirPods → Spatial sound) is the closest option, and the Controls tab links to it.

## Contributing

Report a bug, suggest an improvement, or submit a pull request. [Issues](https://github.com/Soheab/airpods-control/issues) · [Pull requests](https://github.com/Soheab/airpods-control/pulls) · [Changelog](CHANGELOG.md) · [License](LICENSE)

Contact `@soheab_` on Discord. [Discord profile](https://discord.com/users/150665783268212746)
