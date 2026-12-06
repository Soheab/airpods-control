<#
.SYNOPSIS
    One-click setup, build, and install script for PodsControl (Safe AirPods Controller for Windows).
    Zero kernel drivers, zero Windows Test Mode, ultra-low RAM Rust native executable.

.PARAMETER SkipStartup
    Build and install the binary without adding it to Windows Startup.

.PARAMETER NoLaunch
    Build and install without launching PodsControl immediately after.
#>
param(
    [switch]$SkipStartup,
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "  PodsControl - One-Click Setup & Build (Safe User-Space) " -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

function Refresh-UserPath {
    $machinePath = [Environment]::GetEnvironmentVariable("Path", "Machine")
    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $env:Path = "$userPath;$machinePath"

    $cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
    if ((Test-Path $cargoBin) -and ($env:Path -notlike "*$cargoBin*")) {
        $env:Path = "$cargoBin;$env:Path"
    }

    # Locate winget LLVM-MinGW bin directory if installed under LocalAppData\Microsoft\WinGet\Packages
    $wingetPkgs = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages"
    if (Test-Path $wingetPkgs) {
        $llvmMingw = Get-ChildItem -Path $wingetPkgs -Filter "MartinStorsjo.LLVM-MinGW*" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($llvmMingw) {
            $binDir = Get-ChildItem -Path $llvmMingw.FullName -Filter "bin" -Recurse -Directory -ErrorAction SilentlyContinue |
                Where-Object { Test-Path (Join-Path $_.FullName "x86_64-w64-mingw32-clang.exe") } |
                Select-Object -First 1
            if ($binDir -and ($env:Path -notlike "*$($binDir.FullName)*")) {
                $env:Path = "$($binDir.FullName);$env:Path"
            }
        }
    }
}

Refresh-UserPath

# 1. Ensure a C/C++ Linker is available (use lightweight LLVM-MinGW UCRT if MSVC link.exe isn't installed)
$hasMsvc = $false
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vswhere) {
    $vcPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
    if ($vcPath) { $hasMsvc = $true }
}

$targetTriple = "x86_64-pc-windows-msvc"
if (-not $hasMsvc) {
    $targetTriple = "x86_64-pc-windows-gnullvm"
    if (-not (Get-Command "x86_64-w64-mingw32-clang.exe" -ErrorAction SilentlyContinue)) {
        Write-Host "`n[1/4] Installing lightweight LLVM-MinGW (UCRT) linker via winget..." -ForegroundColor Yellow
        winget install --id MartinStorsjo.LLVM-MinGW.UCRT --exact --silent --accept-package-agreements --accept-source-agreements
        Refresh-UserPath
    } else {
        Write-Host "`n[1/4] LLVM-MinGW linker already installed." -ForegroundColor Green
    }
} else {
    Write-Host "`n[1/4] Visual Studio C++ Build Tools detected (using MSVC target)." -ForegroundColor Green
}

# 2. Ensure Rustup & Cargo are installed
if (-not (Get-Command "rustup.exe" -ErrorAction SilentlyContinue)) {
    Write-Host "`n[2/4] Installing Rustup via winget..." -ForegroundColor Yellow
    winget install --id Rustlang.Rustup --exact --silent --accept-package-agreements --accept-source-agreements
    Refresh-UserPath
} else {
    Write-Host "`n[2/4] Rustup already installed." -ForegroundColor Green
}

if (-not (Get-Command "rustup.exe" -ErrorAction SilentlyContinue)) {
    $rustupInitUrl = "https://win.rustup.rs/x86_64"
    $tempExe = Join-Path $env:TEMP "rustup-init.exe"
    Write-Host "      Downloading rustup-init.exe directly..." -ForegroundColor Yellow
    Invoke-WebRequest -Uri $rustupInitUrl -OutFile $tempExe
    & $tempExe -y --default-toolchain "stable-$targetTriple" --no-modify-path
    Refresh-UserPath
}

Write-Host "`n[3/4] Configuring Rust toolchain (stable-$targetTriple)..." -ForegroundColor Yellow
$oldEap = $ErrorActionPreference
$ErrorActionPreference = "Continue"
& rustup toolchain install "stable-$targetTriple" --profile minimal
& rustup default "stable-$targetTriple"
$ErrorActionPreference = $oldEap
Refresh-UserPath

Write-Host "      Rust ready: $(& rustc --version)" -ForegroundColor Green

# 3. Build Release Binary if Cargo.toml exists
$repoRoot = $PSScriptRoot
$cargoToml = Join-Path $repoRoot "Cargo.toml"
if (Test-Path $cargoToml) {
    Write-Host "`n[4/4] Building optimized release executable..." -ForegroundColor Yellow
    Push-Location $repoRoot
    try {
        # Stop running instance if updating
        Get-Process -Name "airpods-control" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
$ErrorActionPreference = "Continue"
& cargo build --release --target $targetTriple
$buildExit = $LASTEXITCODE
$ErrorActionPreference = "Stop"
if ($buildExit -ne 0) {
    throw "cargo build failed with exit code $buildExit"
}

        # Ensure running instances are stopped right before overwriting binaries
        Get-Process -Name "airpods-control", "pods-hci-proxy" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 250

        $builtExe = Join-Path $repoRoot "target\$targetTriple\release\airpods-control.exe"
        $builtProxy = Join-Path $repoRoot "target\$targetTriple\release\pods-hci-proxy.exe"
        $installDir = Join-Path $env:LOCALAPPDATA "PodsControl"
        New-Item -ItemType Directory -Force -Path $installDir | Out-Null
        $installedExe = Join-Path $installDir "airpods-control.exe"
        Copy-Item -Path $builtExe -Destination $installedExe -Force
        if (Test-Path $builtProxy) {
            Copy-Item -Path $builtProxy -Destination (Join-Path $installDir "pods-hci-proxy.exe") -Force
        }

        # Copy safety & restore helper scripts next to the installed binary
        foreach ($scriptName in @("hci-proxy-setup.ps1", "bind-winusb.ps1", "restore-bluetooth.ps1")) {
            $srcScript = Join-Path $repoRoot "scripts\$scriptName"
            if (Test-Path $srcScript) {
                Copy-Item -Path $srcScript -Destination (Join-Path $installDir $scriptName) -Force
            }
        }

        Write-Host "      Installed to: $installedExe" -ForegroundColor Green

        # Create Start Menu shortcut so you can search "PodsControl" or Pin to Taskbar anytime!
        $startMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
        $shortcutPath = Join-Path $startMenuDir "PodsControl.lnk"
        $wsh = New-Object -ComObject WScript.Shell
        $sc = $wsh.CreateShortcut($shortcutPath)
        $sc.TargetPath = $installedExe
        $sc.IconLocation = "$installedExe,0"
        $sc.WorkingDirectory = $installDir
        $sc.Description = "PodsControl - Apple Liquid Glass AirPods Controller"
        $sc.Save()
        Write-Host "      Start Menu shortcut created! (Search 'PodsControl' or right-click taskbar icon -> Pin to taskbar)" -ForegroundColor Green

        if (-not $SkipStartup) {
            $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
            Set-ItemProperty -Path $runKey -Name "PodsControl" -Value "`"$installedExe`" --minimized"
            Write-Host "      Registered 'PodsControl' to run automatically on Windows login." -ForegroundColor Green
        }

        if (-not $NoLaunch) {
            Start-Process -FilePath $installedExe -ArgumentList "--minimized"
            Write-Host "      Launched PodsControl in system tray!" -ForegroundColor Cyan
        }
    } finally {
        Pop-Location
    }
} else {
    Write-Host "`n[4/4] Toolchain ready! (Cargo.toml not created yet — skipping build step)." -ForegroundColor Green
}

Write-Host "`nDone! Safe user-space environment is ready." -ForegroundColor Cyan
