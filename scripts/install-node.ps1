# Installs Node.js 24.24.0 (with npm) into <ToolRoot>/node-v24.24.0 if it is missing, from the
# verified release archive (SHA-256 as nodejs.org publishes it). Used by the Procerion runtime
# adapter on a PC without Node.js: STruC++ and the ST language service run on it. Nothing is
# installed in Windows; the folder can be deleted. Prints the path to node.exe.
param([Parameter(Mandatory = $true)][string]$ToolRoot)
$ErrorActionPreference = 'Stop'
$version = 'v24.24.0'
$toolRoot = Join-Path $ToolRoot "node-$version"
$node = Join-Path $toolRoot "node-$version-win-x64/node.exe"
if (Test-Path -LiteralPath $node) { Write-Output $node; exit 0 }
New-Item -ItemType Directory -Path $toolRoot -Force | Out-Null
$archive = Join-Path $toolRoot "node-$version-win-x64.zip"
Write-Output "Downloading Node.js $version"
$ProgressPreference = 'SilentlyContinue'
Invoke-WebRequest "https://nodejs.org/dist/$version/node-$version-win-x64.zip" -OutFile $archive
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne '97CDE0E6F2BFC44422CDB37EA507CA06F257B8BD70852EE532D44684E46561FC') {
    Remove-Item -LiteralPath $archive -Force
    throw 'The Node.js archive differs from the verified release.'
}
Expand-Archive -LiteralPath $archive -DestinationPath $toolRoot -Force
Remove-Item -LiteralPath $archive -Force
if (-not (Test-Path -LiteralPath $node)) { throw "$node was not found after unpacking." }
Write-Output $node
