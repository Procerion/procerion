param(
    [string]$Endpoint = 'https://localhost:8443',
    [string]$Certificate = (Join-Path $env:LOCALAPPDATA 'OpenPLC Runtime/openplc-runtime/webserver/certOPENPLC.pem')
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
if (-not (Test-Path -LiteralPath $Certificate -PathType Leaf)) { throw 'The public OpenPLC certificate was not found. Give -Certificate.' }
Push-Location $projectRoot
try {
    & (Join-Path $PSScriptRoot 'build-openplc.ps1')
    $localState = Join-Path $projectRoot '.studio'
    New-Item -ItemType Directory -Path $localState -Force | Out-Null
    $publicCa = Join-Path $localState 'openplc-local-ca.pem'
    Copy-Item -LiteralPath $Certificate -Destination $publicCa -Force
    cargo run --locked --manifest-path crates/studio/Cargo.toml -- --open-runtime org.procerion.openplc --runtime-endpoint $Endpoint --runtime-user admin --runtime-ca $publicCa --runtime-probe
    if ($LASTEXITCODE -ne 0) { throw 'Studio ended with an error.' }
} finally { Pop-Location }
