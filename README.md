<p align="center">
  <img src="docs/banner.png" alt="PodsControl, an AirPods app for Windows 11 with battery levels, ear detection and audio switching" width="100%" />
</p>

<h1 align="center">PodsControl: AirPods for Windows 11</h1>

<p align="center">
  See your AirPods battery on Windows, pause media when you take one out, and switch audio output.<br/>
  Free, open source, one app under 1 MB, and no drivers to install.
</p>

<p align="center">
  <a href="https://github.com/Soheab/airpods-control/releases/latest"><img src="https://img.shields.io/github/v/release/Soheab/airpods-control?label=release&color=2563eb" alt="Latest release" /></a>
  <a href="https://github.com/Soheab/airpods-control/releases"><img src="https://img.shields.io/github/downloads/Soheab/airpods-control/total?color=2563eb" alt="Total downloads" /></a>
  <a href="https://github.com/Soheab/airpods-control/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Soheab/airpods-control/ci.yml?branch=main&label=tests" alt="Test status" /></a>
  <a href="https://github.com/Soheab/airpods-control/stargazers"><img src="https://img.shields.io/github/stars/Soheab/airpods-control?color=2563eb" alt="GitHub stars" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Soheab/airpods-control?color=2563eb" alt="MIT license" /></a>
</p>

<p align="center">
  <a href="https://github.com/Soheab/airpods-control/releases/latest/download/PodsControl-windows-x64.zip"><b>Download for Windows 11</b></a>
  &nbsp;·&nbsp; <a href="#features">Features</a>
  &nbsp;·&nbsp; <a href="#supported-airpods-and-beats">Supported models</a>
  &nbsp;·&nbsp; <a href="#questions">Questions</a>
  &nbsp;·&nbsp; <a href="CHANGELOG.md">Changelog</a>
</p>

Windows plays sound through AirPods, but it doesn't show their battery or pause when you take one out. PodsControl adds that, in a small window that lives in the system tray.

| AirPods | Audio | Settings | Case popup |
| :---: | :---: | :---: | :---: |
| <img src="docs/screenshots/airpods.png" alt="AirPods battery levels, ear detection and volume on Windows 11" width="210" /> | <img src="docs/screenshots/audio.png" alt="Switching Windows audio output between AirPods and speakers" width="210" /> | <img src="docs/screenshots/settings.png" alt="PodsControl settings for appearance and performance" width="210" /> | <img src="docs/screenshots/case-popup.png" alt="Popup with AirPods and case battery when the case opens" width="210" /> |

<sub>Rendered by the app with example data, in the Balanced glass mode.</sub>

## Install

1. Pair your AirPods in Windows: **Settings → Bluetooth & devices → Add device**. Hold the button on the case until the light flashes white. ([Microsoft's guide](https://support.microsoft.com/en-us/windows/pair-a-bluetooth-device-in-windows-2be7b51f-6ae9-b757-a3b9-95ee40c3e242))
2. Download [**PodsControl-windows-x64.zip**](https://github.com/Soheab/airpods-control/releases/latest/download/PodsControl-windows-x64.zip) and extract it to a folder you'll keep.
3. Run `PodsControl-windows-x64.exe`.

You need 64-bit Windows 11 and a Bluetooth adapter with Bluetooth LE. To build it yourself, see [Building from source](docs/building.md).

**Updating:** choose **Settings → Check Now**, or right-click the tray icon. PodsControl also checks when it starts. From PowerShell:

```powershell
irm https://raw.githubusercontent.com/Soheab/airpods-control/main/update.ps1 | iex
```

This updates `%LOCALAPPDATA%\PodsControl`. For a copy somewhere else, run the `update.ps1` next to it.

**Uninstalling:** run the `uninstall.ps1` next to the app. It removes the app, its shortcuts and its settings, and leaves other files in the folder alone.

```powershell
powershell -ExecutionPolicy Bypass -File .\uninstall.ps1
```

## Features

- **AirPods battery on Windows.** Levels and charging status for the left AirPod, right AirPod and case, in the window and the tray icon. You can get a notification when they run low.
- **Ear detection.** Media pauses when you take an AirPod out and resumes when you put it back. You can add a delay, or only pause when both are out.
- **Case popup.** Open the case to see all battery levels, like on an iPhone.
- **Audio switching.** Change the Windows output device in one click, or switch between AirPods and speakers automatically.
- **Media controls.** Volume, mute, play, pause, skip and seek.
- **Keyboard shortcuts.** Show the window (`Ctrl+Alt+A`) or switch audio output (`Ctrl+Alt+C`) from anywhere. Change them in **Settings → Shortcuts**.
- **Glass design.** Clear, Frosted, Tinted or Windows Acrylic, with sliders for transparency, blur and edge distortion. **Eco** is the default and the lightest; **Balanced** and **Ultra** bend the background behind the window.
- **Noise control and more**, with [extra software](#noise-control-needs-a-bridge).

## Supported AirPods and Beats

| Model | Battery and ear detection | Noise control, with a bridge |
| --- | :---: | :---: |
| AirPods 1, 2, 3 and 4 | ✓ | |
| AirPods 4 with ANC | ✓ | ✓ |
| AirPods Pro 1 and Pro 2 (Lightning and USB-C) | ✓ | ✓ |
| AirPods Max (Lightning and USB-C) | ✓ | ✓ |
| Powerbeats Pro | ✓ | |
| Beats Fit Pro and Beats Studio Buds | ✓ | ✓ |

These are the models the app recognizes. It has been tested with AirPods Pro 2 (USB-C) on Windows 11 Pro 26H1 with a MediaTek Bluetooth adapter. What you see depends on what your model broadcasts. If yours behaves differently, [open an issue](https://github.com/Soheab/airpods-control/issues).

### Noise control needs a bridge

Noise control, press and hold, Conversation Awareness and similar settings use Apple's own Bluetooth protocol (AAP), which Windows doesn't let apps reach. PodsControl shows them in a **Controls** tab when it finds a bridge: [MagicAAP](https://magicpods.app/magicaap/), a compatible named pipe, or a serial bridge. Bridges are separate software and aren't included. Without one, the tab stays hidden and everything else works.

<details>
<summary>Screenshot of the Controls tab</summary>
<br/>
<img src="docs/screenshots/controls.png" alt="Noise control, press and hold and Conversation Awareness settings for AirPods on Windows" width="280" />
</details>

## Questions

### How do I check my AirPods battery on Windows 11?

Pair and connect your AirPods, then open PodsControl. The levels appear once the AirPods broadcast them, usually within a few seconds. For the case, open the lid with an AirPod inside.

### Why is the battery level rounded to 10%?

That is how AirPods broadcast it over Bluetooth LE.

### Does it pick up other people's AirPods?

It only starts following a pair while your AirPods are connected to this PC, then keeps to that pair. Other AirPods nearby are ignored.

### Does it work on Windows 10?

It is made for and tested on Windows 11.

### Does Spatial Audio work?

No. Apple renders it on the iPhone, iPad or Mac. Windows Sonic is the closest option on Windows.

### Does it install a driver or send data anywhere?

It installs no driver. It only goes online to check GitHub for updates and to download one when you ask for it.

## Contributing

Bug reports, ideas and pull requests are welcome: [issues](https://github.com/Soheab/airpods-control/issues) · [pull requests](https://github.com/Soheab/airpods-control/pulls) · [building from source](docs/building.md). You can also reach `@soheab_` on [Discord](https://discord.com/users/150665783268212746).

PodsControl is written in Rust with Win32, Direct2D and DirectWrite. It was originally built with [Gemini](https://gemini.google.com/) and [Antigravity](https://antigravity.google/). The glass design is inspired by [`liquid-glass-navbar`](https://github.com/soheab-com/liquid-glass-navbar).

[MIT license](LICENSE). PodsControl is not affiliated with or endorsed by Apple. AirPods and Beats are trademarks of Apple Inc.
