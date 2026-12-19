# Installs and tries the Procerion runtime on a WAGO PFC200 G2 (750-8212, 750-8214 and others):
#  1. cross-compiles the runtime and the KNX gateway on this PC (build-pfc200-runtime.ps1),
#  2. copies them to the PFC over SSH and writes runtime.json there (simulated I/O, or the K-bus
#     with -Kbus; control port 7400 with TLS). A running runtime is stopped first; the gateway is
#     put next to the runtime, which starts it when a program with a KNX setup is uploaded,
#  3. makes a TLS certificate on the PFC the first time (the key stays on the device) and fetches
#     the CA here,
#  4. shows firmware, glibc and memory, and starts the runtime in the terminal, or in the
#     background with -Background (log in runtime.log, stop with stop.sh), or not with -NoStart.
# The runtime's password is typed on the PFC's terminal and never ends up in arguments, files or
# logs. The script logs in as admin (root cannot log in over SSH) and uses su for what needs root:
# SSH asks for the admin password at each step (unless an SSH key is set up), and su asks for the
# root password during setup and start.
# Without -Kbus, CODESYS can go on running. With -Kbus the PLC runtime must be set to "None" in
# the web-based management (WBM), because only one program can own the K-bus (DAL).
# With -Autostart the runtime is chosen in WBM like CODESYS: Configuration → PLC Runtime → "none"
# starts Procerion (now and at every boot), "CODESYS V3" stops it. The runtime then logs in the
# PFC's own users (-SystemUsers, admin by default) with the password from WBM → Users; no password
# is stored. WAGO's files are not changed: the script adds /etc/init.d/procerion,
# /etc/rc.d/S99_procerion and the hook /etc/config-tools/events/codesys/procerion, which WAGO's
# config_runtime calls at every change. autostart-remove.sh in the runtime folder removes them.
param(
    [Parameter(Mandatory = $true)][string]$Address,
    [string]$User = 'admin',
    [string]$RemoteDir = '/home/procerion',
    [ValidateRange(1, 99)][int]$Priority = 55,
    # Deletes the uploaded programs on the PFC first.
    [switch]$Fresh,
    # Makes a new TLS certificate (after a new IP address, for example). Choose the new CA in Studio.
    [switch]$NewCertificate,
    # Uses the K-bus of the PFC instead of simulated I/O.
    [switch]$Kbus,
    # Starts the runtime in the background; it goes on when the SSH session ends.
    [switch]$Background,
    # Only installs; does not start the runtime.
    [switch]$NoStart,
    # The PFC starts the runtime when the PLC runtime in WBM is "none"; it logs in the PFC's users.
    [switch]$Autostart,
    # The PFC users who can log in with -Autostart (password from WBM → Users).
    [string[]]$SystemUsers = @('admin')
)
$ErrorActionPreference = 'Stop'
if ($Address -notmatch '^[A-Za-z0-9.-]+$') { throw 'The address can only hold letters, digits, dots and hyphens.' }
if ($User -notmatch '^[a-z_][a-z0-9_-]*$') { throw 'Invalid user name.' }
if ($RemoteDir -notmatch '^/[A-Za-z0-9/_.-]+$') { throw 'Invalid folder on the PFC.' }
foreach ($name in $SystemUsers) { if ($name -notmatch '^[a-z_][a-z0-9_-]*$') { throw "Invalid PFC user: $name" } }
$systemUsersJson = if ($Autostart) { ', "system_users": [' + (($SystemUsers | ForEach-Object { '"' + $_ + '"' }) -join ', ') + ']' } else { '' }
$projectRoot = Split-Path -Parent $PSScriptRoot
# Also into Studio's runtime package, so later versions can go from Studio.
$built = @(& (Join-Path $PSScriptRoot 'build-pfc200-runtime.ps1') -Package)
$binary = $built[-1]
$gateway = $built[-2]
$ethercat = $built[-3]
# The HMI gateway and the adapter it starts (runtime v0.17.0).
$adapter = $built[-4]
$hmiGateway = $built[-5]
# The PROFINET bus driver (DCP now): drivers/profinet/, and runnable by hand for naming devices.
$profinet = $built[-6]
if (-not (Test-Path $profinet)) { throw "PROFINET driver not found: $profinet" }
# The OPC UA server (runtime v0.73.0), started by the runtime when a program carries opcua.json.
$opcua = $built[-7]
if (-not (Test-Path $opcua)) { throw "OPC UA server not found: $opcua" }
if (-not (Test-Path $hmiGateway)) { throw "HMI gateway not found: $hmiGateway" }
if (-not (Test-Path $adapter)) { throw "Adapter not found: $adapter" }
if (-not (Test-Path $gateway)) { throw "KNX gateway not found: $gateway" }
if (-not (Test-Path $ethercat)) { throw "EtherCAT driver not found: $ethercat" }
$manifest = Get-Content (Join-Path $projectRoot 'crates/procerion-runtime/Cargo.toml') -Raw
$version = if ($manifest -match '(?m)^version\s*=\s*"([^"]+)"') { $Matches[1] } else { 'ukjent' }
$gatewayManifest = Get-Content (Join-Path $projectRoot 'crates/knx-gateway/Cargo.toml') -Raw
$gatewayVersion = if ($gatewayManifest -match '(?m)^version\s*=\s*"([^"]+)"') { $Matches[1] } else { 'ukjent' }
Write-Output "Built: procerion-runtime v$version and procerion-knx-gateway v$gatewayVersion"
$lab = Join-Path $projectRoot 'target/procerion-pfc200-lab'
New-Item -ItemType Directory -Path $lab -Force | Out-Null
$utf8 = New-Object System.Text.UTF8Encoding($false)
# Everything to upload is in one folder, copied to the login user's home folder on the PFC with
# one scp. (Not /tmp: old files owned by root cannot be overwritten there.)
$staging = Join-Path $lab 'procerion-upload'
if (Test-Path $staging) { Remove-Item -Recurse -Force $staging }
New-Item -ItemType Directory -Path $staging | Out-Null
# The shell scripts shared with the .ipk (scripts/release-pfc200-ipk.mjs) are in scripts/pfc200/.
function Get-Shared([string]$Name) {
    [IO.File]::ReadAllText((Join-Path $PSScriptRoot "pfc200/$Name"), $utf8)
}
function Write-Lf([string]$Name, [string]$Text) {
    $path = Join-Path $staging $Name
    [IO.File]::WriteAllText($path, ($Text -replace "`r`n", "`n"), $utf8)
    $path
}
$ioKind = if ($Kbus) { "kbus" } else { "simulated" }
Copy-Item $binary (Join-Path $staging 'procerion-runtime.new')
Copy-Item $gateway (Join-Path $staging 'procerion-knx-gateway.new')
Copy-Item $hmiGateway (Join-Path $staging 'procerion-hmi-gateway.new')
Copy-Item $adapter (Join-Path $staging 'procerion-runtime-adapter.new')
Copy-Item $opcua (Join-Path $staging 'procerion-opcua.new')
# The EtherCAT bus driver goes in drivers/ethercat/ with its manifest (runtime v0.12.0).
Copy-Item $ethercat (Join-Path $staging 'procerion-ethercat.new')
$driverManifest = Get-Content (Join-Path $projectRoot 'drivers/ethercat/driver.toml') -Raw
Write-Lf 'procerion-ethercat.toml' $driverManifest | Out-Null
Copy-Item $profinet (Join-Path $staging 'procerion-profinet.new')
Write-Lf 'procerion-profinet.toml' (Get-Content (Join-Path $projectRoot 'drivers/profinet/driver.toml') -Raw) | Out-Null
$config = Write-Lf 'procerion-runtime.json' @"
{
  "programs_dir": "programs",
  "io": { "kind": "$ioKind" },
  "realtime_priority": $Priority,
  "control": { "listen": "0.0.0.0:7400", "tls": { "certificate": "tls/server.pem", "key": "tls/server.key" }$systemUsersJson }
}
"@
$start = Write-Lf 'procerion-start.sh' (Get-Shared 'start.sh')
$backgroundScript = Write-Lf 'procerion-start-background.sh' (Get-Shared 'start-background.sh')
$stopScript = Write-Lf 'procerion-stop.sh' (Get-Shared 'stop.sh')
$initScript = Write-Lf 'procerion-init.sh' (Get-Shared 'procerion-init.sh')
$hookScript = Write-Lf 'procerion-hook.sh' (Get-Shared 'procerion-hook.sh')
$removeScript = Write-Lf 'procerion-autostart-remove.sh' (Get-Shared 'autostart-remove.sh')
$setup = Write-Lf 'procerion-setup.sh' @'
#!/bin/sh
# Runs as root (via su) in the upload directory: installs the uploaded files, shows the device
# and leaves the control port's CA there for the login user to fetch. The CA is public; the key
# stays in tls/.
set -e
src=$(pwd) dir=$1 host=$2 fresh=$3 renew=$4 autostart=$5
# Left over from earlier versions of this script, which uploaded to /tmp.
rm -f /tmp/procerion-runtime.new /tmp/procerion-runtime.json /tmp/procerion-start.sh /tmp/procerion-setup.sh /tmp/procerion-ca.pem
mkdir -p "$dir"
cd "$dir"
# A running runtime is stopped first (its KNX gateway ends with it).
if [ -f stop.sh ] || pidof procerion-runtime >/dev/null; then sh "$src/procerion-stop.sh"; fi
mv -f "$src/procerion-runtime.new" procerion-runtime
mv -f "$src/procerion-knx-gateway.new" procerion-knx-gateway
mv -f "$src/procerion-hmi-gateway.new" procerion-hmi-gateway
mv -f "$src/procerion-runtime-adapter.new" procerion-runtime-adapter
mv -f "$src/procerion-opcua.new" procerion-opcua
mkdir -p drivers/ethercat
mv -f "$src/procerion-ethercat.new" drivers/ethercat/procerion-ethercat
mv -f "$src/procerion-ethercat.toml" drivers/ethercat/driver.toml
mkdir -p drivers/profinet
mv -f "$src/procerion-profinet.new" drivers/profinet/procerion-profinet
mv -f "$src/procerion-profinet.toml" drivers/profinet/driver.toml
chown -R root:root drivers
chmod 700 drivers/ethercat/procerion-ethercat
chmod 644 drivers/ethercat/driver.toml
chmod 700 drivers/profinet/procerion-profinet
chmod 644 drivers/profinet/driver.toml
mv -f "$src/procerion-runtime.json" runtime.json
mv -f "$src/procerion-start.sh" start.sh
mv -f "$src/procerion-start-background.sh" start-background.sh
mv -f "$src/procerion-stop.sh" stop.sh
mv -f "$src/procerion-autostart-remove.sh" autostart-remove.sh
chown root:root autostart-remove.sh
chmod 700 autostart-remove.sh
# Before v0.16.1 the init script and the hook were called procerion-runtime, like the
# runtime: "pidof procerion-runtime" found the scripts themselves.
if [ -f /etc/init.d/procerion-runtime ]; then
    rm -f /etc/rc.d/S99_procerion-runtime /etc/config-tools/events/codesys/procerion-runtime /etc/init.d/procerion-runtime
    echo 'Autostart with the old names (procerion-runtime) removed.'
fi
if [ "$autostart" = 1 ]; then
    sed "s#@DIR@#$dir#" "$src/procerion-init.sh" > /etc/init.d/procerion
    cp "$src/procerion-hook.sh" /etc/config-tools/events/codesys/procerion
    chown root:root /etc/init.d/procerion /etc/config-tools/events/codesys/procerion
    chmod 755 /etc/init.d/procerion /etc/config-tools/events/codesys/procerion
    ln -sf /etc/init.d/procerion /etc/rc.d/S99_procerion
    echo "Autostart: the PLC runtime in WBM is now $(cat /etc/specific/rtsversion 2>/dev/null || echo unknown) (0 = none = Procerion)."
fi
rm -f "$src/procerion-init.sh" "$src/procerion-hook.sh"
rm -f "$src/procerion-setup.sh"
# The uploads belong to the login user; root runs them, so root must own them.
chown root:root procerion-runtime procerion-knx-gateway procerion-hmi-gateway procerion-runtime-adapter procerion-opcua runtime.json start.sh start-background.sh stop.sh
chmod 700 procerion-runtime procerion-knx-gateway procerion-hmi-gateway procerion-runtime-adapter procerion-opcua start.sh start-background.sh stop.sh
chmod 600 runtime.json
if [ "$fresh" = 1 ]; then rm -rf programs; fi
if [ "$renew" = 1 ]; then rm -rf tls; fi
echo '== Device'
grep -i firmware /etc/REVISIONS 2>/dev/null || echo 'Firmware: /etc/REVISIONS is missing'
uname -a
/lib/libc.so.6 2>/dev/null | head -n 1 || true
free -m | head -n 2
echo "Clock: $(date)"
echo "Installed: $(./procerion-runtime --version), $(./procerion-knx-gateway --version), HMI gateway, OPC UA server and adapter, EtherCAT driver in drivers/ethercat, $(drivers/profinet/procerion-profinet --version)"
echo '== Network interfaces (EtherCAT needs one of its own, not in a bridge)'
ip -br link 2>/dev/null || ls /sys/class/net
for bridge in /sys/class/net/*/brif; do [ -d "$bridge" ] && echo "Bridge $(basename $(dirname $bridge)): $(ls $bridge | tr '
' ' ')"; done
if pidof codesys3 >/dev/null || pidof plclinux_rt >/dev/null; then echo 'CODESYS is running (expected; the K-bus is not used yet).'; fi
if [ ! -f tls/server.pem ]; then ./procerion-runtime certificate tls --host "$host"; fi
cp tls/ca.pem "$src/procerion-ca.pem"
chmod 644 "$src/procerion-ca.pem"
'@
$target = "$User@$Address"
Write-Output "Copying the runtime to $target ..."
scp -q -r $staging "${target}:"
if ($LASTEXITCODE -ne 0) { throw 'Copying to the PFC failed.' }
$freshFlag = if ($Fresh) { '1' } else { '0' }
$renewFlag = if ($NewCertificate) { '1' } else { '0' }
$autostartFlag = if ($Autostart) { '1' } else { '0' }
# The address and the folder are checked above and hold neither quotes nor spaces. su keeps the
# working folder, so the setup finds the files where it stands.
Write-Output 'Setup as root (su asks for the root password) ...'
ssh -t $target "cd procerion-upload && su -c 'sh ./procerion-setup.sh $RemoteDir $Address $freshFlag $renewFlag $autostartFlag' root"
if ($LASTEXITCODE -ne 0) { throw 'The setup on the PFC failed.' }
$ca = Join-Path $lab "ca-$Address.pem"
scp -q "${target}:procerion-upload/procerion-ca.pem" $ca
if ($LASTEXITCODE -ne 0) { throw 'Could not fetch the CA certificate from the PFC.' }
Write-Output ''
Write-Output "CA for Studio: $ca"
Write-Output "In Studio: choose 'Procerion Runtime', address tls://${Address}:7400, and choose the CA file above."
Write-Output ''
if ($Autostart -and -not $NoStart) {
    Write-Output 'Starting the runtime if the PLC runtime in WBM is "none" (su asks for the root password) ...'
    ssh -t $target "su -c '/etc/init.d/procerion start' root"
    Write-Output "Choose Procerion in WBM: Configuration → PLC Runtime → PLC Runtime Version 'none' (CODESYS V3 stops Procerion)."
    Write-Output "Log in from Studio with a PFC user ($($SystemUsers -join ', ')) and the password from WBM → Users."
    Write-Output "Log:   ssh -t $target `"su -c 'tail -f $RemoteDir/runtime.log' root`""
    Write-Output "Status: ssh -t $target `"su -c '/etc/init.d/procerion status' root`" (system log: grep procerion /var/log/messages)"
    Write-Output 'The RUN/STOP switch controls the program: STOP stops it with the outputs off, RUN starts it again.'
    Write-Output "Over SSH (as root): /etc/init.d/procerion start | stop | restart | status"
} elseif ($NoStart) {
    Write-Output "Installed in $RemoteDir. Start with start.sh or start-background.sh, stop with stop.sh (as root)."
} elseif ($Background) {
    Write-Output 'Starting the runtime in the background as root (su asks for the root password) ...'
    ssh -t $target "su -c '$RemoteDir/start-background.sh' root"
    if ($LASTEXITCODE -ne 0) { throw 'The runtime did not start.' }
    Write-Output "Log:   ssh -t $target `"su -c 'tail -f $RemoteDir/runtime.log' root`""
    Write-Output "Stop:  ssh -t $target `"su -c '$RemoteDir/stop.sh' root`""
} else {
    Write-Output 'Starting the runtime as root (su asks for the root password) ...'
    ssh -t $target "su -c '$RemoteDir/start.sh' root"
}
