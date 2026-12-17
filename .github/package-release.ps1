$ErrorActionPreference = 'Stop'

$package = 'dist/PodsControl'
$notices = Join-Path $package 'third-party-licenses'
New-Item -ItemType Directory -Force -Path $notices | Out-Null
Copy-Item 'target/release/airpods-control.exe' (Join-Path $package 'PodsControl-windows-x64.exe')
Copy-Item 'LICENSE' $package
Copy-Item 'update.ps1' $package
Copy-Item 'uninstall.ps1' $package

$metadataJson = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) {
    throw 'Cargo could not resolve the Windows release dependencies.'
}
$metadata = $metadataJson | ConvertFrom-Json
$resolvedIds = $metadata.resolve.nodes.id
$dependencies = $metadata.packages |
    Where-Object { $_.id -in $resolvedIds -and $_.id -ne $metadata.resolve.root } |
    Sort-Object name, version

$index = foreach ($dependency in $dependencies) {
    $source = Split-Path -Parent $dependency.manifest_path
    $licenseFiles = @(Get-ChildItem -LiteralPath $source -File |
        Where-Object { $_.Name -match '^(LICENSE|LICENCE|COPYING|COPYRIGHT|NOTICE|UNLICENSE|AUTHORS)([._-]|$)' })
    if ($dependency.license_file) {
        $licenseFiles += Get-Item -LiteralPath (Join-Path $source $dependency.license_file)
    }
    if ($licenseFiles.Count -eq 0) {
        throw "No license text found for $($dependency.name) $($dependency.version)."
    }

    $name = "$($dependency.name)-$($dependency.version)"
    $destination = Join-Path $notices $name
    New-Item -ItemType Directory -Force -Path $destination | Out-Null
    foreach ($file in ($licenseFiles | Sort-Object FullName -Unique)) {
        Copy-Item -LiteralPath $file.FullName -Destination $destination
    }
    $sourceUrl = "https://static.crates.io/crates/$($dependency.name)/$name.crate"
    "$name | $($dependency.license) | $sourceUrl"
}

@('Third-party dependencies resolved for x86_64-pc-windows-msvc', 'Package | License | Source archive', '') + $index |
    Set-Content -Encoding utf8 (Join-Path $notices 'INDEX.txt')

Compress-Archive -Path "$package/*" -DestinationPath 'dist/PodsControl-windows-x64.zip' -Force
