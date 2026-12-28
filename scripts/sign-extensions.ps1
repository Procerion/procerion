# Makes and signs the catalog of extensions that Studio's page Extensions reads (Studio
# 0.999.364), on the computer that has the update key: downloads the packages of a release of
# procerion-extensions and of the newest release of procerion-cnc, writes extensions.json with
# what each package's store.toml tells and its SHA-256, writes SHA256SUMS and SHA256SUMS.sig, and
# uploads the three to the release of procerion-extensions. Studio reads them from its *latest*
# release, so the release must be published. Run it again after a new release of procerion-cnc.
#
#   powershell -File scripts\sign-extensions.ps1 [-Tag v0.999.364] [-Publish]
#   powershell -File scripts\sign-extensions.ps1 -DryRun      (makes and checks the files, uploads nothing)
#
# The key comes from -Key, else PROCERION_UPDATE_KEY_FILE, else
# Documents/Procerion/Keys/procerion-update.key, as for scripts/sign-release.ps1.
param(
    [string]$Tag,
    [string]$Organization = 'Procerion',
    [string]$Key,
    [switch]$Publish,
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
if (-not $Key) { $Key = $env:PROCERION_UPDATE_KEY_FILE }
if (-not $Key) { $Key = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Procerion/Keys/procerion-update.key' }
if (-not (Test-Path $Key)) { throw "The update key is not at $Key (give -Key or PROCERION_UPDATE_KEY_FILE)." }
$extensions = "$Organization/procerion-extensions"
$cnc = "$Organization/procerion-cnc"
if (-not $Tag) { $Tag = gh release view -R $extensions --json tagName --jq .tagName }
$cncTag = gh release view -R $cnc --json tagName --jq .tagName
if (-not $Tag -or -not $cncTag) { throw 'The releases were not found.' }

$work = Join-Path ([IO.Path]::GetTempPath()) "procerion-extensions-$Tag-$PID"
$assets = Join-Path $work 'assets'
$others = Join-Path $work 'cnc'
New-Item -ItemType Directory -Path $assets, $others -Force | Out-Null

function Invoke-Runtime([string[]]$Arguments) {
    cargo run --release --locked -q -p procerion-runtime -- @Arguments
    if ($LASTEXITCODE -ne 0) { throw "procerion-runtime $($Arguments[0]) failed." }
}

Push-Location $projectRoot
try {
    gh release download $Tag -R $extensions -D $assets --pattern 'org.procerion.*.zip'
    if ($LASTEXITCODE -ne 0) { throw "Could not download the release $Tag of $extensions." }
    gh release download $cncTag -R $cnc -D $others --pattern 'org.procerion.*.zip'
    if ($LASTEXITCODE -ne 0) { throw "Could not download the release $cncTag of $cnc." }

    # Each package at the address of its own release, which never changes.
    $packages = @(Get-ChildItem $assets -Filter '*.zip' | ForEach-Object { "$($_.FullName)=https://github.com/$extensions/releases/download/$Tag/$($_.Name)" })
    $packages += @(Get-ChildItem $others -Filter '*.zip' | ForEach-Object { "$($_.FullName)=https://github.com/$cnc/releases/download/$cncTag/$($_.Name)" })
    $index = Join-Path $assets 'extensions.json'
    cargo run --release --locked -q -p plc-catalog --example extension_index -- $index @packages
    if ($LASTEXITCODE -ne 0) { throw 'The catalog was not made.' }

    Invoke-Runtime @('sign-sums', $assets, '--key', $Key)
    Invoke-Runtime @('verify-sums', $assets)
    if ($DryRun) {
        Write-Output "The catalog with $($packages.Count) packages is in $assets; nothing is uploaded."
        return
    }
    gh release upload $Tag $index (Join-Path $assets 'SHA256SUMS') (Join-Path $assets 'SHA256SUMS.sig') --clobber -R $extensions
    if ($LASTEXITCODE -ne 0) { throw 'Uploading the catalog failed.' }
    if ($Publish) {
        gh release edit $Tag --draft=false --latest -R $extensions
        if ($LASTEXITCODE -ne 0) { throw 'Publishing the release failed.' }
    }
    Write-Output "The catalog with $($packages.Count) packages is signed and uploaded to $extensions $Tag."
} finally {
    Pop-Location
    if (-not $DryRun) { Remove-Item -Recurse -Force $work }
}
