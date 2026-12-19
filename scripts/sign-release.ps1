# Signs a draft release that GitHub Actions built (release.yml), on the computer that has the
# update key; CI never sees the key. Downloads the release's files with gh, signs the PFC200
# runtime package (update-signature.json, which runtime v0.74.0 and later require) both in
# procerion-runtime-<version>-linux-arm.zip and inside the Windows zip, where Studio offers it as
# an update, writes SHA256SUMS and SHA256SUMS.sig over the files, checks them against the keys the
# runtime trusts, and uploads the files again. -Publish then makes the draft a release.
#
#   powershell -File scripts\sign-release.ps1 [-Tag v0.999.324] [-Publish]
#   powershell -File scripts\sign-release.ps1 -From dist    (signs the files of a local folder, no GitHub)
#
# The key comes from -Key, else PROCERION_UPDATE_KEY_FILE, else
# Documents/Procerion/Keys/procerion-update.key, as for scripts/build-pfc200-runtime.ps1 -Package.
param(
    [string]$Tag,
    [string]$Repository = 'Procerion/procerion',
    [string]$Key,
    [switch]$Publish,
    [string]$From
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
# Windows' own tar writes zip files (a tar from Git or MSYS earlier in PATH does not).
$tar = Join-Path $env:SystemRoot 'System32/tar.exe'
if (-not (Test-Path $tar)) { throw "$tar is missing." }
if (-not $Tag) {
    $manifest = Get-Content (Join-Path $projectRoot 'crates/studio/Cargo.toml') -Raw
    if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'The Studio version was not found.' }
    $Tag = "v$($Matches[1])"
}
if (-not $Key) { $Key = $env:PROCERION_UPDATE_KEY_FILE }
if (-not $Key) { $Key = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Procerion/Keys/procerion-update.key' }
if (-not (Test-Path $Key)) { throw "The update key is not at $Key (give -Key or PROCERION_UPDATE_KEY_FILE)." }

$work = Join-Path ([IO.Path]::GetTempPath()) "procerion-release-$Tag"
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
$assets = Join-Path $work 'assets'
New-Item -ItemType Directory -Path $assets -Force | Out-Null

function Invoke-Runtime([string[]]$Arguments) {
    # The runtime of this tree: it has the signing commands and the built-in public keys.
    Push-Location $projectRoot
    try {
        cargo run --release --locked -q -p procerion-runtime -- @Arguments
        if ($LASTEXITCODE -ne 0) { throw "procerion-runtime $($Arguments[0]) failed." }
    } finally { Pop-Location }
}

function Write-Zip([string]$File, [string]$Folder, [string]$Name) {
    Remove-Item -Force $File
    & $tar -a -c -f $File -C $Folder $Name
    if ($LASTEXITCODE -ne 0) { throw "Could not write $File." }
}

try {
    if ($From) {
        Copy-Item (Join-Path (Resolve-Path $From) '*') $assets
    } else {
        gh release download $Tag -R $Repository -D $assets
        if ($LASTEXITCODE -ne 0) { throw "Could not download the release $Tag of $Repository." }
    }
    $arm = Get-ChildItem $assets -Filter 'procerion-runtime-*-linux-arm.zip' | Select-Object -First 1
    $windows = Get-ChildItem $assets -Filter 'procerion-*-windows-x86_64.zip' | Select-Object -First 1
    if (-not $arm -or -not $windows) { throw "The release $Tag has no runtime package or no Windows zip." }

    # 1. The runtime package.
    $armFolder = Join-Path $work 'arm'
    Expand-Archive -LiteralPath $arm.FullName -DestinationPath $armFolder
    $package = Join-Path $armFolder 'linux-arm'
    Invoke-Runtime @('sign-update', $package, '--key', $Key)
    Write-Zip $arm.FullName $armFolder 'linux-arm'

    # 2. The same signed package inside the Windows zip.
    $winFolder = Join-Path $work 'windows'
    Expand-Archive -LiteralPath $windows.FullName -DestinationPath $winFolder
    $top = Get-ChildItem $winFolder -Directory | Select-Object -First 1
    $inside = Join-Path $top.FullName 'packages/org.procerion.runtime/bin/runtime/linux-arm'
    if (-not (Test-Path $inside)) { throw 'The Windows zip has no runtime package.' }
    Remove-Item -Recurse -Force $inside
    Copy-Item -Recurse $package $inside
    Write-Zip $windows.FullName $winFolder $top.Name

    # 3. SHA256SUMS and its signature over every file, checked against the built-in keys.
    Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $assets 'SHA256SUMS'), (Join-Path $assets 'SHA256SUMS.sig')
    Invoke-Runtime @('sign-sums', $assets, '--key', $Key)
    Invoke-Runtime @('verify-sums', $assets)

    # 4. Back to the folder, or to the release.
    if ($From) {
        Copy-Item (Join-Path $assets '*') (Resolve-Path $From) -Force
        Write-Output "The files in $From are signed."
        return
    }
    $files = Get-ChildItem $assets -File | ForEach-Object { $_.FullName }
    gh release upload $Tag @files --clobber -R $Repository
    if ($LASTEXITCODE -ne 0) { throw 'Uploading the signed files failed.' }
    if ($Publish) {
        gh release edit $Tag --draft=false -R $Repository
        if ($LASTEXITCODE -ne 0) { throw 'Publishing the release failed.' }
        Write-Output "The release $Tag is signed and published."
    } else {
        Write-Output "The release $Tag is signed; it is still a draft (publish with -Publish or on GitHub)."
    }
} finally {
    if (Test-Path $work) { Remove-Item -Recurse -Force $work }
}
