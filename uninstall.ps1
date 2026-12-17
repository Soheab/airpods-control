<#
.SYNOPSIS
    Cleanly uninstalls PodsControl from Windows.
.DESCRIPTION
    Stops running PodsControl processes, removes the login startup entry,
    Start Menu shortcut, installed files, and saved configuration. Files in the
    install folder that PodsControl did not install are kept.

    When the script is saved next to the executable (as it is in the release ZIP and in
    setup.ps1 installs) that folder is uninstalled; otherwise %LOCALAPPDATA%\PodsControl.

.PARAMETER InstallDir
    Folder that contains the PodsControl executable.
#>
param(
    [string]$InstallDir
)

$ErrorActionPreference = "SilentlyContinue"
$exeNames = @("airpods-control.exe", "PodsControl-windows-x64.exe")

if (-not $InstallDir) {
    $InstallDir = Join-Path $env:LOCALAPPDATA "PodsControl"
    if ($PSScriptRoot) {
        foreach ($name in $exeNames) {
            if (Test-Path (Join-Path $PSScriptRoot $name)) { $InstallDir = $PSScriptRoot; break }
        }
    }
}

Write-Host "Uninstalling PodsControl from $InstallDir..." -ForegroundColor Cyan

# 1. Stop running processes (source installs and the release ZIP use different exe names)
Stop-Process -Name "airpods-control", "PodsControl-windows-x64" -Force
Start-Sleep -Milliseconds 500

# 2. Remove Launch-at-Login registry entry
$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
if (Get-ItemProperty -Path $runKey -Name "PodsControl" -ErrorAction SilentlyContinue) {
    Remove-ItemProperty -Path $runKey -Name "PodsControl"
    Write-Host "  [OK] Removed startup registry entry" -ForegroundColor Green
}

# Remove the notification identity
$aumidKey = "HKCU:\Software\Classes\AppUserModelId\Soheab.PodsControl"
if (Test-Path $aumidKey) {
    Remove-Item -Recurse -Force $aumidKey
    Write-Host "  [OK] Removed notification registration" -ForegroundColor Green
}

# 3. Remove Start Menu shortcut
$shortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\PodsControl.lnk"
if (Test-Path $shortcut) {
    Remove-Item -Force $shortcut
    Write-Host "  [OK] Removed Start Menu shortcut" -ForegroundColor Green
}

# 4. Remove the files PodsControl installs. Anything else in the folder (for example a
#    Bluetooth driver backup from older versions) is left alone, and so is the folder.
$installDir = $InstallDir
if (Test-Path $installDir) {
    $owned = @(
        "airpods-control.exe", "airpods-control.exe.old",
        "PodsControl-windows-x64.exe", "PodsControl-windows-x64.exe.old",
        "update.ps1", "uninstall.ps1", "LICENSE", "third-party-licenses"
    )
    $failed = @()
    foreach ($name in $owned) {
        $path = Join-Path $installDir $name
        if (Test-Path $path) {
            Remove-Item -Recurse -Force $path
            if (Test-Path $path) { $failed += $name }
        }
    }
    $left = @(Get-ChildItem -Force -LiteralPath $installDir)
    if ($left.Count -eq 0) {
        Remove-Item -Force $installDir
        Write-Host "  [OK] Removed $installDir" -ForegroundColor Green
    } else {
        Write-Host "  [OK] Removed PodsControl files from $installDir" -ForegroundColor Green
        $others = $left | Where-Object { $failed -notcontains $_.Name }
        if ($others) {
            Write-Host "       Kept files PodsControl didn't install: $(($others.Name) -join ', ')" -ForegroundColor Yellow
        }
    }
    if ($failed) {
        Write-Host "  [!!] Could not remove: $($failed -join ', ') (is PodsControl still running?)" -ForegroundColor Red
    }
}

# 5. Remove saved configuration
$configDir = Join-Path $env:APPDATA "PodsControl"
if (Test-Path $configDir) {
    Remove-Item -Recurse -Force $configDir
    Write-Host "  [OK] Removed $configDir" -ForegroundColor Green
}

Write-Host "PodsControl has been uninstalled." -ForegroundColor Green
