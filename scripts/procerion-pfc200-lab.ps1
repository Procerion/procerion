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
$start = Write-Lf 'procerion-start.sh' @'
#!/bin/sh
# Starts the runtime in this terminal; the password is read here and passed in its environment.
cd "$(dirname "$0")" || exit 1
if pidof procerion-runtime >/dev/null; then
    echo "procerion-runtime is already running (pid $(pidof procerion-runtime))."
    exit 1
fi
user=${PROCERION_RUNTIME_USER:-lab}
printf 'Choose a password for the user %s: ' "$user"
stty -echo
read -r password
stty echo
echo
[ -n "$password" ] || { echo 'Empty password.'; exit 1; }
echo "The runtime starts. Connect from Studio as $user. Stop with Ctrl+C."
PROCERION_RUNTIME_USER=$user PROCERION_RUNTIME_PASSWORD=$password exec ./procerion-runtime --config runtime.json
'@
$backgroundScript = Write-Lf 'procerion-start-background.sh' @'
#!/bin/sh
# Starts the runtime in the background; it goes on after the SSH session ends. The password is
# read here and passed in the runtime's environment only. Output goes to runtime.log.
cd "$(dirname "$0")" || exit 1
if pidof procerion-runtime >/dev/null; then
    echo "procerion-runtime is already running (pid $(pidof procerion-runtime))."
    exit 1
fi
user=${PROCERION_RUNTIME_USER:-lab}
printf 'Choose a password for the user %s: ' "$user"
stty -echo
read -r password
stty echo
echo
[ -n "$password" ] || { echo 'Empty password.'; exit 1; }
[ -f runtime.log ] && mv -f runtime.log runtime.log.1
PROCERION_RUNTIME_USER=$user PROCERION_RUNTIME_PASSWORD=$password nohup ./procerion-runtime --config runtime.json > runtime.log 2>&1 < /dev/null &
unset password
sleep 2
if pidof procerion-runtime >/dev/null; then
    echo "The runtime runs in the background (pid $(pidof procerion-runtime)). Log: $(pwd)/runtime.log"
    head -n 5 runtime.log
else
    echo 'The runtime did not start:'
    cat runtime.log
    exit 1
fi
'@
$stopScript = Write-Lf 'procerion-stop.sh' @'
#!/bin/sh
# Stops the runtime; the KNX gateway ends with it.
pid=$(pidof procerion-runtime) || { echo 'procerion-runtime is not running.'; exit 0; }
kill $pid
i=0
while pidof procerion-runtime >/dev/null && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
if pidof procerion-runtime >/dev/null; then kill -9 $(pidof procerion-runtime); fi
pidof procerion-knx-gateway >/dev/null && kill $(pidof procerion-knx-gateway)
pidof procerion-hmi-gateway >/dev/null && kill $(pidof procerion-hmi-gateway)
pidof procerion-opcua >/dev/null && kill $(pidof procerion-opcua)
echo 'procerion-runtime is stopped.'
'@
$initScript = Write-Lf 'procerion-init.sh' @'
#!/bin/sh
# Procerion runtime on a WAGO PFC. It runs while the PLC runtime chosen in the web-based
# management is "none" (/etc/specific/rtsversion 0, WAGO's custom runtime), so it never shares
# the K-bus with CODESYS. Logins use the PFC's own users (control.system_users in runtime.json).
# Every step is written to the system log with the tag "procerion" (/var/log/messages).
DIR=@DIR@
log() { logger -t procerion "$*"; echo "$*"; }
version() { cat /etc/specific/rtsversion 2>/dev/null || echo unknown; }
selected() { [ "$(version)" = "0" ]; }
# The runtime's own executable, not just a process of that name (a script's process gets the
# script's file name). "(deleted)" after an update replaced it while running.
running() {
    for p in $(pidof procerion-runtime); do
        case "$(readlink /proc/$p/exe 2>/dev/null)" in "$DIR/procerion-runtime"*) return 0 ;; esac
    done
    return 1
}
start() {
    running && { log "runtime already running (pid $(pidof procerion-runtime))"; return 0; }
    cd "$DIR" || { log "cannot start: $DIR is missing"; return 1; }
    # CODESYS lets go of the K-bus when it has ended.
    i=0
    while { pidof codesys3 >/dev/null || pidof plclinux_rt >/dev/null; } && [ $i -lt 30 ]; do sleep 1; i=$((i + 1)); done
    if pidof codesys3 >/dev/null || pidof plclinux_rt >/dev/null; then
        log "cannot start: CODESYS is still running after 30 s"
        return 1
    fi
    [ -f runtime.log ] && mv -f runtime.log runtime.log.1
    # setsid: the runtime leaves the session of whoever started it (the web-based management,
    # an SSH login), so it is not ended with it.
    detach=; command -v setsid >/dev/null 2>&1 && detach=setsid
    (unset PROCERION_RUNTIME_USER PROCERION_RUNTIME_PASSWORD
     exec $detach nohup ./procerion-runtime --config runtime.json > runtime.log 2>&1 < /dev/null) &
    sleep 2
    if running; then
        log "runtime started (pid $(pidof procerion-runtime)), PLC runtime 'none' in WBM"
    else
        log "runtime did not start; last lines of $DIR/runtime.log:"
        tail -n 5 runtime.log | while IFS= read -r line; do log "  $line"; done
        return 1
    fi
}
stop() {
    running || return 0
    sh "$DIR/stop.sh" >/dev/null 2>&1
    log "runtime stopped (PLC runtime in WBM: $(version))"
}
status() {
    echo "PLC runtime in WBM: $(version) (0 = none = Procerion)"
    echo "RUN/STOP switch: $(/etc/config-tools/get_run_stop_switch_value 2>/dev/null || echo unknown)"
    if running; then echo "procerion-runtime: running (pid $(pidof procerion-runtime))"; else echo "procerion-runtime: not running"; fi
    [ -f "$DIR/runtime.log" ] && { echo "--- $DIR/runtime.log"; tail -n 15 "$DIR/runtime.log"; }
}
# One at a time: the hook can run twice during one change in WBM.
LOCK=/tmp/procerion-init.lock
i=0
while ! mkdir "$LOCK" 2>/dev/null && [ $i -lt 60 ]; do sleep 1; i=$((i + 1)); done
trap 'rmdir "$LOCK" 2>/dev/null' EXIT
case "$1" in
    start) if selected; then start; else log "PLC runtime in WBM is $(version), not 'none': Procerion stays stopped"; fi ;;
    stop) stop ;;
    restart) stop; selected && start ;;
    # From WAGO's events/codesys hook: run exactly when "none" is chosen.
    follow) log "PLC runtime changed in WBM: $(version)"; if selected; then start; else stop; fi ;;
    status) status ;;
    *) echo "Usage: $0 start|stop|restart|follow|status"; exit 1 ;;
esac
exit 0
'@
$hookScript = Write-Lf 'procerion-hook.sh' @'
#!/bin/sh
# Run by WAGO's config_runtime ("config") and /etc/init.d/runtime ("start", "stop") through
# run-parts when the PLC runtime is changed in the web-based management. In the background, so
# the web-based management does not wait while CODESYS ends.
[ "$1" = config ] || [ "$1" = start ] || [ "$1" = stop ] || exit 0
detach=; command -v setsid >/dev/null 2>&1 && detach=setsid
$detach /etc/init.d/procerion follow </dev/null >/dev/null 2>&1 &
exit 0
'@
$removeScript = Write-Lf 'procerion-autostart-remove.sh' @'
#!/bin/sh
# Removes the Procerion autostart (init script, boot link, WBM hook); the runtime stays installed.
rm -f /etc/rc.d/S99_procerion /etc/config-tools/events/codesys/procerion /etc/init.d/procerion
# Names before v0.16.1.
rm -f /etc/rc.d/S99_procerion-runtime /etc/config-tools/events/codesys/procerion-runtime /etc/init.d/procerion-runtime
echo 'Autostart removed. Start the runtime with start.sh or start-background.sh.'
'@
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
