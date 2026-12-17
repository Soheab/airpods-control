<#
.SYNOPSIS
    Cleanly uninstalls PodsControl from Windows.
.DESCRIPTION
    Stops running PodsControl processes, removes the login startup entry,
    Start Menu shortcut, installed binaries, and saved configuration.
#>

$ErrorActionPreference = "SilentlyContinue"

Write-Host "Uninstalling PodsControl..." -ForegroundColor Cyan

# 1. Stop running processes
Stop-Process -Name "airpods-control" -Force
Start-Sleep -Milliseconds 300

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

# 4. Remove installed binaries and helper scripts
$installDir = Join-Path $env:LOCALAPPDATA "PodsControl"
if (Test-Path $installDir) {
    Remove-Item -Recurse -Force $installDir
    Write-Host "  [OK] Removed $installDir" -ForegroundColor Green
}

# 5. Remove saved configuration
$configDir = Join-Path $env:APPDATA "PodsControl"
if (Test-Path $configDir) {
    Remove-Item -Recurse -Force $configDir
    Write-Host "  [OK] Removed $configDir" -ForegroundColor Green
}

Write-Host "PodsControl has been uninstalled." -ForegroundColor Green
