# Cross-compiles the Procerion runtime, the KNX gateway and the EtherCAT and PROFINET drivers for
# the WAGO PFC200 G2 (ARMv7 hard-float, glibc 2.28 or later) on Windows, with Zig and
# cargo-zigbuild. Needs neither Docker nor the WAGO SDK. Also builds the HMI gateway (Logic
# Studio's library without the desktop parts), the OPC UA server and the runtime's adapter plugin,
# which both start. Prints the paths, the runtime last.
# -Package also puts the runtime, the KNX gateway, the HMI gateway with the adapter and the bus
# drivers in Studio's runtime package (packages/org.procerion.runtime/bin/runtime/linux-arm/ with
# runtime.toml), so Studio can offer and install the new runtime over the control port (runtime
# v0.14.0 and later). The folder is signed (update-signature.json, runtime v0.74.0 takes only
# signed updates) with the secret key in PROCERION_UPDATE_KEY_FILE, else
# Documents/Procerion/Keys/procerion-update.key when it is there.
param([switch]$Package)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$target = 'armv7-unknown-linux-gnueabihf'
$glibc = '2.28'
Push-Location $projectRoot
try {
    $zig = (& (Join-Path $PSScriptRoot 'install-zig.ps1') -ToolRoot (Join-Path $projectRoot '.studio/toolchains') | Select-Object -Last 1)
    $env:PATH = (Split-Path -Parent (Resolve-Path $zig)) + [IO.Path]::PathSeparator + $env:PATH
    if (-not ((rustup target list --installed) -contains $target)) {
        rustup target add $target
        if ($LASTEXITCODE -ne 0) { throw "Could not install the Rust target $target." }
    }
    if (-not (Get-Command cargo-zigbuild -ErrorAction SilentlyContinue)) {
        cargo install cargo-zigbuild --version 0.24.1 --locked
        if ($LASTEXITCODE -ne 0) { throw 'Could not install cargo-zigbuild.' }
    }
    # cargo-zigbuild makes .bat wrappers that rustc cannot start from a path with spaces
    # (C:\Users\First Last, for example). The short 8.3 path has no spaces.
    $cache = Join-Path $env:LOCALAPPDATA 'cargo-zigbuild'
    New-Item -ItemType Directory -Path $cache -Force | Out-Null
    $env:CARGO_ZIGBUILD_CACHE_DIR = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($cache).ShortPath
    if ($env:CARGO_ZIGBUILD_CACHE_DIR.Contains(' ')) { throw "Found no path without spaces for $cache (8.3 names are turned off)." }
    cargo zigbuild --release --locked -p procerion-runtime -p procerion-knx-gateway -p procerion-ethercat -p procerion-profinet --target "$target.$glibc"
    if ($LASTEXITCODE -ne 0) { throw 'Krysskompilering av runtimen feilet.' }
    cargo zigbuild --release --locked -p procerion-runtime-adapter -p procerion-opcua --target "$target.$glibc"
    if ($LASTEXITCODE -ne 0) { throw 'Krysskompilering av adapteren og OPC UA-serveren feilet.' }
    # Studio is a workspace of its own; without "gui" there is no window, file dialog or keyring.
    cargo zigbuild --release --locked --manifest-path crates/studio/Cargo.toml --no-default-features --bin procerion-hmi-gateway --target "$target.$glibc"
    if ($LASTEXITCODE -ne 0) { throw 'Krysskompilering av HMI-gatewayen feilet.' }
    if ($Package) {
        $release = Join-Path $projectRoot "target/$target/release"
        $folder = Join-Path $projectRoot 'packages/org.procerion.runtime/bin/runtime/linux-arm'
        if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
        New-Item -ItemType Directory -Path (Join-Path $folder 'drivers/ethercat') -Force | Out-Null
        Copy-Item (Join-Path $release 'procerion-runtime') $folder
        Copy-Item (Join-Path $release 'procerion-knx-gateway') $folder
        Copy-Item (Join-Path $release 'procerion-runtime-adapter') $folder
        Copy-Item (Join-Path $release 'procerion-opcua') $folder
        Copy-Item (Join-Path $projectRoot "crates/studio/target/$target/release/procerion-hmi-gateway") $folder
        Copy-Item (Join-Path $release 'procerion-ethercat') (Join-Path $folder 'drivers/ethercat')
        Copy-Item (Join-Path $projectRoot 'drivers/ethercat/driver.toml') (Join-Path $folder 'drivers/ethercat')
        New-Item -ItemType Directory -Path (Join-Path $folder 'drivers/profinet') -Force | Out-Null
        Copy-Item (Join-Path $release 'procerion-profinet') (Join-Path $folder 'drivers/profinet')
        Copy-Item (Join-Path $projectRoot 'drivers/profinet/driver.toml') (Join-Path $folder 'drivers/profinet')
        $manifest = Get-Content (Join-Path $projectRoot 'crates/procerion-runtime/Cargo.toml') -Raw
        $version = if ($manifest -match '(?m)^version\s*=\s*"([^"]+)"') { $Matches[1] } else { throw 'The runtime version was not found.' }
        [IO.File]::WriteAllText((Join-Path $folder 'runtime.toml'), "version = `"$version`"`ntarget = `"linux-arm`"`n", (New-Object System.Text.UTF8Encoding($false)))
        $key = $env:PROCERION_UPDATE_KEY_FILE
        if (-not $key) { $key = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Procerion/Keys/procerion-update.key' }
        if (Test-Path $key) {
            cargo run --offline --release --locked -q -p procerion-runtime -- sign-update $folder --key $key
            if ($LASTEXITCODE -ne 0) { throw 'Signing the runtime package failed.' }
        } else {
            Write-Warning "The runtime package is not signed (no key at $key): a runtime from v0.74.0 refuses it."
        }
        Write-Host "The runtime package has runtime v$version for linux-arm: $folder"
    }
    # The lab script reads these from the end; a new one goes first.
    Write-Output (Join-Path $projectRoot "target/$target/release/procerion-opcua")
    Write-Output (Join-Path $projectRoot "target/$target/release/procerion-profinet")
    Write-Output (Join-Path $projectRoot "crates/studio/target/$target/release/procerion-hmi-gateway")
    Write-Output (Join-Path $projectRoot "target/$target/release/procerion-runtime-adapter")
    Write-Output (Join-Path $projectRoot "target/$target/release/procerion-ethercat")
    Write-Output (Join-Path $projectRoot "target/$target/release/procerion-knx-gateway")
    Write-Output (Join-Path $projectRoot "target/$target/release/procerion-runtime")
} finally { Pop-Location }
