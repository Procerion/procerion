$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
Push-Location $projectRoot
try {
    cargo build --locked -p procerion-openplc
    if ($LASTEXITCODE -ne 0) { throw 'Bygging av adapteren feilet.' }
    $binaryName = if ([System.Environment]::OSVersion.Platform -eq 'Win32NT') { 'procerion-openplc.exe' } else { 'procerion-openplc' }
    $packageBin = Join-Path $projectRoot 'packages/org.procerion.openplc/bin'
    New-Item -ItemType Directory -Path $packageBin -Force | Out-Null
    $packageBinaryName = if ($binaryName.EndsWith('.exe')) { 'procerion-openplc-v0.10.4.exe' } else { $binaryName }
    Copy-Item -LiteralPath (Join-Path $projectRoot "target/debug/$binaryName") -Destination (Join-Path $packageBin $packageBinaryName) -Force
    # Earlier adapter versions are not referenced by package.toml; a running one stays.
    Get-ChildItem -LiteralPath $packageBin -File -Filter 'procerion-openplc*' |
        Where-Object { $_.Name -ne $packageBinaryName } |
        Remove-Item -ErrorAction SilentlyContinue
    # Procerion's licences and the notices of the third-party parts go with the package.
    foreach ($file in 'LICENSE', 'LICENSE-MIT', 'THIRD-PARTY-NOTICES.md') {
        Copy-Item -LiteralPath (Join-Path $projectRoot $file) -Destination (Join-Path $packageBin $file) -Force
    }
    $toolchain = Join-Path $packageBin 'toolchain'
    New-Item -ItemType Directory -Path $toolchain -Force | Out-Null
    foreach ($file in 'build-openplc-test.ps1', 'compile-openplc.mjs', 'compiler-diagnostics.mjs', 'gvl-locations.mjs', 'iec-standard-library.mjs', 'openplc-configuration.mjs', 'st-source-scan.mjs', 'st-rewrite.mjs') {
        Copy-Item -LiteralPath (Join-Path $projectRoot "scripts/$file") -Destination (Join-Path $toolchain $file) -Force
    }
    Write-Output 'OpenPLC-adapteren er bygget og installert lokalt. Ingen OpenPLC-runtime er installert.'
} finally { Pop-Location }
