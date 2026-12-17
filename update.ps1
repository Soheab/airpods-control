<#
.SYNOPSIS
    Updates PodsControl to the latest GitHub release.

.DESCRIPTION
    Downloads the latest release ZIP, stops PodsControl, replaces the executable and
    starts it again in the system tray. Settings and the login entry are kept.

    The script updates the PodsControl executable in -InstallDir. When the script is
    saved next to the executable (as it is in the release ZIP and in source installs)
    that folder is used; otherwise it defaults to %LOCALAPPDATA%\PodsControl.

    One-line update from PowerShell:
        irm https://raw.githubusercontent.com/Soheab/airpods-control/main/update.ps1 | iex

.PARAMETER InstallDir
    Folder that contains the PodsControl executable.

.PARAMETER Force
    Reinstall even when the installed version is already the latest.

.PARAMETER NoLaunch
    Do not start PodsControl after updating.
#>
param(
    [string]$InstallDir,
    [switch]$Force,
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$repo = "Soheab/airpods-control"
$assetName = "PodsControl-windows-x64.zip"
$exeNames = @("airpods-control.exe", "PodsControl-windows-x64.exe")

function Find-InstalledExe([string]$dir) {
    foreach ($name in $exeNames) {
        $candidate = Join-Path $dir $name
        if (Test-Path $candidate) { return $candidate }
    }
    return $null
}

if (-not $InstallDir) {
    if ($PSScriptRoot -and (Find-InstalledExe $PSScriptRoot)) {
        $InstallDir = $PSScriptRoot
    } else {
        $InstallDir = Join-Path $env:LOCALAPPDATA "PodsControl"
    }
}

$targetExe = Find-InstalledExe $InstallDir
if (-not $targetExe) {
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $targetExe = Join-Path $InstallDir "airpods-control.exe"
    Write-Host "No existing install found; installing to $targetExe" -ForegroundColor Yellow
}

Write-Host "Checking for the latest PodsControl release..." -ForegroundColor Cyan
$release = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases/latest" `
    -Headers @{ "User-Agent" = "PodsControl-Updater"; "Accept" = "application/vnd.github+json" }
$latest = $release.tag_name.TrimStart("v", "V")

$current = $null
if (Test-Path $targetExe) {
    $current = (Get-Item $targetExe).VersionInfo.ProductVersion
}
Write-Host "  Installed: $(if ($current) { $current } elseif (Test-Path $targetExe) { 'unknown version' } else { 'none' })   Latest: $latest"

if (-not $Force -and $current) {
    try {
        if ([version]$current -ge [version]$latest) {
            Write-Host "PodsControl is already up to date." -ForegroundColor Green
            return
        }
    } catch {
        # Unparseable version string: fall through and update.
    }
}

$asset = $release.assets | Where-Object { $_.name -eq $assetName } | Select-Object -First 1
if (-not $asset) { throw "Release $($release.tag_name) has no $assetName asset." }

$work = Join-Path $env:TEMP "PodsControl-update-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Force -Path $work | Out-Null
try {
    $zip = Join-Path $work $assetName
    Write-Host "Downloading $($release.tag_name)..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $zip -UseBasicParsing

    $expected = $null
    if ($asset.PSObject.Properties.Name -contains "digest" -and $asset.digest -like "sha256:*") {
        $expected = $asset.digest.Substring(7)
    }
    if ($expected) {
        $actual = (Get-FileHash -Algorithm SHA256 $zip).Hash
        if ($actual -ne $expected) { throw "Checksum mismatch for $assetName." }
        Write-Host "  SHA-256 verified." -ForegroundColor Green
    }

    $extract = Join-Path $work "extract"
    Expand-Archive -Path $zip -DestinationPath $extract -Force
    $newExe = Get-ChildItem -Path $extract -Filter "PodsControl-windows-x64.exe" -Recurse | Select-Object -First 1
    if (-not $newExe) { throw "The release ZIP does not contain PodsControl-windows-x64.exe." }

    # Builds without version info (v0.1.0 and older) can't be compared by version above, so
    # compare the files: an identical exe needs no reinstall or restart.
    if (-not $Force -and (Test-Path $targetExe) -and
        (Get-FileHash -Algorithm SHA256 $targetExe).Hash -eq (Get-FileHash -Algorithm SHA256 $newExe.FullName).Hash) {
        Write-Host "PodsControl is already up to date ($($release.tag_name))." -ForegroundColor Green
        return
    }

    Write-Host "Stopping PodsControl..." -ForegroundColor Cyan
    Get-Process -Name "airpods-control", "PodsControl-windows-x64" -ErrorAction SilentlyContinue |
        Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500

    # Keep a backup so a failed copy can be rolled back.
    $backup = "$targetExe.old"
    if (Test-Path $targetExe) { Move-Item -Force $targetExe $backup }
    try {
        Copy-Item -Path $newExe.FullName -Destination $targetExe -Force
        Unblock-File -Path $targetExe -ErrorAction SilentlyContinue
    } catch {
        if (Test-Path $backup) { Move-Item -Force $backup $targetExe }
        throw
    }
    Remove-Item -Force $backup -ErrorAction SilentlyContinue

    # Keep the helper scripts next to the executable for the next update or an uninstall.
    foreach ($name in @("update.ps1", "uninstall.ps1")) {
        $newScript = Get-ChildItem -Path $extract -Filter $name -Recurse | Select-Object -First 1
        if ($newScript) { Copy-Item -Path $newScript.FullName -Destination (Join-Path $InstallDir $name) -Force }
    }

    Write-Host "Updated to $($release.tag_name)." -ForegroundColor Green
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}

if (-not $NoLaunch) {
    Start-Process -FilePath $targetExe -ArgumentList "--minimized"
    Write-Host "PodsControl is running in the system tray." -ForegroundColor Cyan
}
