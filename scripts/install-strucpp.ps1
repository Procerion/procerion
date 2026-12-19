# Installs STruC++ 0.8.1 into <ToolRoot>/strucpp-0.8.1 if it is missing, from the verified
# release archive (SHA-256 as GitHub publishes it for the v0.8.1 release). Used by the Procerion
# runtime adapter's build role. OpenPLC builds keep STruC++ 0.7.0 (build-openplc-test.ps1).
param([Parameter(Mandatory = $true)][string]$ToolRoot)
$ErrorActionPreference = 'Stop'
$toolRoot = Join-Path $ToolRoot 'strucpp-0.8.1'
$package = Join-Path $toolRoot 'node_modules/strucpp'
if (Test-Path -LiteralPath (Join-Path $package 'dist/index.js')) { exit 0 }
New-Item -ItemType Directory -Path $toolRoot -Force | Out-Null
$archive = Join-Path $toolRoot 'strucpp-0.8.1.tgz'
Write-Output 'Downloading STruC++ 0.8.1'
Invoke-WebRequest 'https://github.com/Autonomy-Logic/STruCpp/releases/download/v0.8.1/strucpp-0.8.1.tgz' -OutFile $archive
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne 'DC964997E2B4C65F00EC0A11F079F073D52099731042646C8730815F0DC98AAF') { throw 'The compiler archive differs from the verified release.' }
npm.cmd install --prefix $toolRoot --ignore-scripts --no-audit --no-fund $archive
if ($LASTEXITCODE -ne 0) { throw 'Preparing the compiler failed.' }
