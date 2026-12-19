param([string]$SourceFile = '', [string]$OutputRoot = '')
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../..')).Path
if (-not $SourceFile) { $SourceFile = Join-Path $PSScriptRoot 'Main.st' }
if (-not $OutputRoot) { $OutputRoot = Join-Path $repo '.studio/wago-blink-build' }
& (Join-Path $repo 'scripts/build-openplc-test.ps1') -SourceFile $SourceFile -OutputRoot $OutputRoot -ProtocolConfigRoot (Join-Path $PSScriptRoot 'conf') -TaskIntervalMs 100 -ProgramInstance MainInstance -TaskName MainTask
if ($LASTEXITCODE -ne 0) { throw 'ST build failed' }
Write-Output "Package includes runtime-owned Modbus TCP configuration. No upload or PLC command was performed."
