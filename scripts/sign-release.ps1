# Signs a draft release that GitHub Actions built (release.yml), on the computer that has the
# update key; CI never sees the key. Downloads the release's files with gh, signs the PFC200
# runtime package (update-signature.json, which runtime v0.74.0 and later require) both in
# procerion-runtime-<version>-linux-arm.zip and inside the Windows zip and the Linux and macOS .tar.gz, where
# Studio offers it as an update, writes SHA256SUMS and SHA256SUMS.sig over the files, checks them against the keys the
# runtime trusts, and uploads the files again. It also makes the installer (setup.exe) again from the
# signed folder with scripts/release-installer.mjs and Inno Setup 6, so the installer holds the
# signed package; -NoInstaller leaves the installer out of the release instead. -Publish then
# makes the draft a release.
#
#   powershell -File scripts\sign-release.ps1 [-Tag v0.999.324] [-Publish] [-NoInstaller]
#   powershell -File scripts\sign-release.ps1 -From dist    (signs the files of a local folder, no GitHub)
#
# The key comes from -Key, else PROCERION_UPDATE_KEY_FILE, else
# Documents/Procerion/Keys/procerion-update.key, as for scripts/build-pfc200-runtime.ps1 -Package.
param(
    [string]$Tag,
    [string]$Repository = 'Procerion/procerion',
    [string]$Key,
    [switch]$Publish,
    [string]$From,
    [switch]$NoInstaller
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
    # The .ipk for the first installation again from the signed package (same files plus the signature).
    Get-ChildItem $assets -Filter 'procerion-runtime_*_armhf.ipk' | Remove-Item -Force
    node (Join-Path $projectRoot 'scripts/release-pfc200-ipk.mjs') --package $package --out $assets
    if ($LASTEXITCODE -ne 0) { throw 'The .ipk was not made.' }

    # 2. The same signed package inside the Windows zip.
    $winFolder = Join-Path $work 'windows'
    Expand-Archive -LiteralPath $windows.FullName -DestinationPath $winFolder
    $top = Get-ChildItem $winFolder -Directory | Select-Object -First 1
    $inside = Join-Path $top.FullName 'packages/org.procerion.runtime/bin/runtime/linux-arm'
    if (-not (Test-Path $inside)) { throw 'The Windows zip has no runtime package.' }
    Remove-Item -Recurse -Force $inside
    Copy-Item -Recurse $package $inside
    Write-Zip $windows.FullName $winFolder $top.Name

    # 2a. And inside the Linux and macOS folders, written again with release-tar.mjs, which gives the
    # programs their modes from their contents (unpacked on Windows they have none).
    foreach ($linux in Get-ChildItem $assets -Filter 'procerion-*.tar.gz') {
        $linuxFolder = Join-Path $work ($linux.Name -replace '\.tar\.gz$', '')
        New-Item -ItemType Directory -Path $linuxFolder -Force | Out-Null
        & $tar -x -f $linux.FullName -C $linuxFolder
        if ($LASTEXITCODE -ne 0) { throw "Could not unpack $($linux.Name)." }
        $linuxTop = Get-ChildItem $linuxFolder -Directory | Select-Object -First 1
        $inside = Join-Path $linuxTop.FullName 'packages/org.procerion.runtime/bin/runtime/linux-arm'
        if (-not (Test-Path $inside)) { throw "$($linux.Name) has no runtime package." }
        Remove-Item -Recurse -Force $inside
        Copy-Item -Recurse $package $inside
        node (Join-Path $projectRoot 'scripts/release-tar.mjs') $linuxTop.FullName $linux.FullName
        if ($LASTEXITCODE -ne 0) { throw "Could not write $($linux.Name)." }
    }

    # 2b. The installer again from the signed folder, so it holds the signed runtime package too,
    # with the newest packages of the extensions and CNC repositories.
    $setup = Get-ChildItem $assets -Filter 'procerion-*-setup.exe' | Select-Object -First 1
    if ($NoInstaller) {
        if ($setup) {
            Remove-Item -Force $setup.FullName
            if (-not $From) { gh release delete-asset $Tag $setup.Name -R $Repository --yes | Out-Null }
        }
    } else {
        $extensions = Join-Path $work 'extensions'
        New-Item -ItemType Directory -Path $extensions -Force | Out-Null
        if ($From) {
            Get-ChildItem (Resolve-Path $From) -Filter 'org.procerion.*.zip' | Copy-Item -Destination $extensions
        } else {
            foreach ($repo in 'procerion-extensions', 'procerion-cnc') {
                gh release download -R "Procerion/$repo" -D $extensions --pattern 'org.procerion.*.zip'
                if ($LASTEXITCODE -ne 0) { Write-Output "No release of ${repo}: the installer is made without its packages." }
            }
        }
        if ($setup) { Remove-Item -Force $setup.FullName }
        # The version of the release itself: this tree may already be on the next one.
        if ($top.Name -notmatch '^procerion-(\d[\d.]*)-windows-x86_64$') { throw "The Windows zip holds $($top.Name), which names no version." }
        node (Join-Path $projectRoot 'scripts/release-installer.mjs') --tree $top.FullName --out $assets --packages $extensions --version $Matches[1]
        if ($LASTEXITCODE -ne 0) { throw 'The installer was not made (Inno Setup 6: winget install JRSoftware.InnoSetup, or give -NoInstaller).' }
    }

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
    } elseif ((gh release view $Tag -R $Repository --json isDraft --jq .isDraft) -eq 'true') {
        Write-Output "The release $Tag is signed; it is still a draft (publish with -Publish or on GitHub)."
    } else {
        Write-Output "The release $Tag is signed; it was already published, and its files are replaced."
    }
} finally {
    if (Test-Path $work) { Remove-Item -Recurse -Force $work }
}
