param([int]$Port = 18080)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
Push-Location $projectRoot
try {
    & (Join-Path $PSScriptRoot 'build-openplc.ps1')
    $binaryName = if ([System.Environment]::OSVersion.Platform -eq 'Win32NT') { 'procerion-api-fixture.exe' } else { 'procerion-api-fixture' }
    Write-Output 'API TEST SERVER: runs no PLC/ST code. User/password are test/test. Ctrl+C stops the server.'
    & (Join-Path $projectRoot "target/debug/$binaryName") $Port
    if ($LASTEXITCODE -ne 0) { throw 'The test server could not start. Check that the port is free.' }
} finally { Pop-Location }
