# Building PodsControl from source

You need 64-bit Windows 11, [Git](https://gitforwindows.org/) and, for the setup script, [WinGet](https://learn.microsoft.com/en-us/windows/package-manager/winget/).

## Build and install with one script

```powershell
git clone https://github.com/Soheab/airpods-control.git
cd airpods-control
powershell -ExecutionPolicy Bypass -File .\setup.ps1
```

[`setup.ps1`](../setup.ps1) installs Rust if it is missing and sets the default toolchain. It uses MSVC when it finds the Visual Studio C++ Build Tools, and otherwise installs [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw) (UCRT). It then installs the app to `%LOCALAPPDATA%\PodsControl`, adds a Start Menu shortcut, registers launch at login, and starts the app in the tray.

- `-SkipStartup` skips launch at login.
- `-NoLaunch` doesn't start the app afterwards.

To update, pull the latest changes and run the script again.

## Build with Cargo

With the stable [Rust](https://rustup.rs/) MSVC toolchain and the Visual Studio C++ Build Tools:

```powershell
cargo build --release
.\target\release\airpods-control.exe
```

Before opening a pull request, run the same checks as [CI](../.github/workflows/ci.yml):

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Where things are

| File | What it does |
| --- | --- |
| [`src/main.rs`](../src/main.rs) | Windows, tray icon, ear detection logic |
| [`src/ble_scanner.rs`](../src/ble_scanner.rs), [`src/protocol.rs`](../src/protocol.rs) | Reading and decoding what AirPods broadcast |
| [`src/pod_tracker.rs`](../src/pod_tracker.rs) | Telling your AirPods apart from others nearby |
| [`src/aap_bridge.rs`](../src/aap_bridge.rs) | Noise control and other settings over a bridge |
| [`src/ui.rs`](../src/ui.rs), [`src/ui/`](../src/ui) | The tabs and the case popup |
| [`src/d2d_canvas.rs`](../src/d2d_canvas.rs), [`src/glass_shader.rs`](../src/glass_shader.rs) | Drawing and the glass effect |
| [`src/icon_art.rs`](../src/icon_art.rs) | The app and tray icon |

In debug builds, saving `glass-theme.json` changes the glass look right away, without a rebuild.
