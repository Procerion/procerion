# Builds the Procerion Runtime adapter and puts it in its package's bin/ with the toolchain scripts it runs.
# -Release builds it optimised (the release build on GitHub); without it, a debug build.
param([switch]$Release)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
Push-Location $projectRoot
try {
    $buildProfile = if ($Release) { 'release' } else { 'debug' }
    if ($Release) { cargo build --release --locked -p procerion-runtime-adapter } else { cargo build --locked -p procerion-runtime-adapter }
    if ($LASTEXITCODE -ne 0) { throw 'Bygging av adapteren feilet.' }
    $binaryName = if ([System.Environment]::OSVersion.Platform -eq 'Win32NT') { 'procerion-runtime-adapter.exe' } else { 'procerion-runtime-adapter' }
    $packageBin = Join-Path $projectRoot 'packages/org.procerion.runtime/bin'
    New-Item -ItemType Directory -Path $packageBin -Force | Out-Null
    $packageBinaryName = if ($binaryName.EndsWith('.exe')) { 'procerion-runtime-adapter-v0.11.16.exe' } else { $binaryName }
    Copy-Item -LiteralPath (Join-Path $projectRoot "target/$buildProfile/$binaryName") -Destination (Join-Path $packageBin $packageBinaryName) -Force
    # Earlier adapter versions are not referenced by package.toml; a running one stays.
    Get-ChildItem -LiteralPath $packageBin -File -Filter 'procerion-runtime-adapter*' |
        Where-Object { $_.Name -ne $packageBinaryName } |
        Remove-Item -ErrorAction SilentlyContinue
    # Procerion's licences and the notices of the third-party parts go with the package.
    foreach ($file in 'LICENSE-MIT', 'LICENSE-APACHE', 'NOTICE', 'THIRD-PARTY-NOTICES.md') {
        Copy-Item -LiteralPath (Join-Path $projectRoot $file) -Destination (Join-Path $packageBin $file) -Force
    }
    $toolchain = Join-Path $packageBin 'toolchain'
    New-Item -ItemType Directory -Path $toolchain -Force | Out-Null
    foreach ($file in 'compile-openplc.mjs', 'compiler-diagnostics.mjs', 'gvl-locations.mjs', 'iec-standard-library.mjs', 'openplc-configuration.mjs', 'st-source-scan.mjs', 'st-rewrite.mjs', 'install-strucpp.ps1', 'install-zig.ps1', 'install-node.ps1', 'install-toolchain.mjs') {
        Copy-Item -LiteralPath (Join-Path $projectRoot "scripts/$file") -Destination (Join-Path $toolchain $file) -Force
    }
    Write-Output 'Adapteren for Procerion-runtimen er bygget og installert lokalt.'
} finally { Pop-Location }
