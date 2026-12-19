param([string]$CompilerPackage = '', [string]$ToolRoot = '', [string]$SourceFile = '', [string]$OutputRoot = '', [string]$ProtocolConfigRoot = '', [ValidateRange(1,60000)][int]$TaskIntervalMs = 100, [ValidatePattern('\A[A-Za-z_][A-Za-z_0-9]{0,63}\z')][string]$ProgramInstance = 'MainInstance', [ValidatePattern('\A[A-Za-z_][A-Za-z_0-9]{0,63}\z')][string]$TaskName = 'MainTask')
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$toolRoot = Join-Path $(if ($ToolRoot) { $ToolRoot } else { Join-Path $projectRoot '.studio/toolchains' }) 'strucpp-0.7.0'
if (-not $CompilerPackage) {
    $CompilerPackage = Join-Path $toolRoot 'node_modules/strucpp'
    if (-not (Test-Path -LiteralPath (Join-Path $CompilerPackage 'dist/index.js'))) {
        New-Item -ItemType Directory -Path $toolRoot -Force | Out-Null
        $archive = Join-Path $toolRoot 'strucpp-0.7.0.tgz'
        Invoke-WebRequest 'https://github.com/Autonomy-Logic/STruCpp/releases/download/v0.7.0/strucpp-0.7.0.tgz' -OutFile $archive
        if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne '8D78AE92D931B87C06145520222D1491206F424C147EC66EA84653CB8B0E1BE5') { throw 'The compiler archive differs from the verified release.' }
        npm.cmd install --prefix $toolRoot --ignore-scripts --no-audit --no-fund $archive
        if ($LASTEXITCODE -ne 0) { throw 'Preparing the compiler failed.' }
    }
}
$CompilerPackage = (Resolve-Path -LiteralPath $CompilerPackage).Path
$output = if ($OutputRoot) { $OutputRoot } else { Join-Path $projectRoot '.studio/openplc-milestone' }
$build = Join-Path $output ('build-' + [Guid]::NewGuid().ToString('N'))
$generated = Join-Path $build 'generated'
New-Item -ItemType Directory -Path $generated -Force | Out-Null
$source = if ($SourceFile) { $SourceFile } else { Join-Path $projectRoot 'examples/openplc-milestone/Main.st' }
Write-Output '[1/3] Compiling Structured Text with STruC++ 0.7.0'
node (Join-Path $PSScriptRoot 'compile-openplc.mjs') $CompilerPackage $source $generated $TaskIntervalMs $ProgramInstance $TaskName
if ($LASTEXITCODE -ne 0) { Write-Output 'ST compilation failed. See diagnostics above.'; exit 1 }
Write-Output '[2/3] Validating debug map'
$map = Get-Content -LiteralPath (Join-Path $generated 'debug-map.json') -Raw | ConvertFrom-Json
# The fixed milestone source has an explicit CONFIGURATION with MainInstance.
if (-not $SourceFile -and ($map.leaves.Count -ne 3 -or $map.leaves[0].path -ne 'MAININSTANCE.EXPECTED' -or $map.leaves[1].path -ne 'MAININSTANCE.COUNTER' -or $map.leaves[2].path -ne 'MAININSTANCE.PULSE')) { throw 'The debug map does not match the bounded milestone test.' }
Copy-Item -LiteralPath (Join-Path $generated 'debug-map.json') -Destination (Join-Path $output 'debug-map.json') -Force
if ($ProtocolConfigRoot) {
    $configFile = Join-Path $ProtocolConfigRoot 'modbus_master.json'
    if (-not (Test-Path -LiteralPath $configFile -PathType Leaf)) { throw 'Missing modbus_master.json in protocol configuration' }
    if ((Get-Item -LiteralPath $configFile).Length -gt 262144) { throw 'The Modbus configuration is larger than 256 KiB' }
    $null = Get-Content -LiteralPath $configFile -Raw | ConvertFrom-Json
    $configOutput = Join-Path $generated 'conf'
    New-Item -ItemType Directory -Path $configOutput -Force | Out-Null
    Copy-Item -LiteralPath $configFile -Destination (Join-Path $configOutput 'modbus_master.json') -Force
    Write-Output 'Including explicit runtime Modbus configuration in package'
}
Write-Output '[3/3] Packaging generated runtime sources'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = Join-Path $build 'program.zip'
[IO.Compression.ZipFile]::CreateFromDirectory($generated, $zip)
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
Copy-Item -LiteralPath $zip -Destination (Join-Path $output 'program.zip') -Force
$manifest = "compiler = `"STruC++ 0.7.0`"`nsha256 = `"$hash`"`nmd5 = `"$($map.md5)`"`n"
[IO.File]::WriteAllText((Join-Path $output 'artifact.toml'), $manifest, [Text.UTF8Encoding]::new($false))
Write-Output 'Test package built. No upload or PLC command was run.'
Write-Output (Join-Path $output 'program.zip')
