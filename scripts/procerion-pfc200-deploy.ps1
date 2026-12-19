# Deploys the Procerion runtime and the KNX gateway to a WAGO PFC200 G2 in one command:
# cross-compiles both, stops the running runtime, installs and starts the runtime in the
# background (it goes on when the SSH session ends). The program is uploaded from Studio as
# usual; when it has a KNX setup, the runtime starts the gateway itself.
#
#   .\scripts\procerion-pfc200-deploy.ps1 -Address 192.168.10.90 -Kbus
#
# SSH asks for the admin password, su for the root password, and the PFC for the password of the
# runtime's user (typed on the PFC's terminal, never in arguments, files or logs). With an SSH
# key for admin there is no admin password to type. See procerion-pfc200-lab.ps1 for the details.
param(
    [Parameter(Mandatory = $true)][string]$Address,
    [string]$User = 'admin',
    [string]$RemoteDir = '/home/procerion',
    [ValidateRange(1, 99)][int]$Priority = 55,
    # The K-bus of the PFC instead of simulated I/O (PLC runtime "None" in WBM).
    [switch]$Kbus,
    # Deletes the uploaded programs on the PFC first.
    [switch]$Fresh,
    # Makes a new TLS certificate; choose the new CA in Studio.
    [switch]$NewCertificate,
    # Starts the runtime in the terminal instead of in the background.
    [switch]$Foreground,
    # The PFC starts the runtime when the PLC runtime in WBM is "none"; logins with the PFC's users.
    [switch]$Autostart,
    [string[]]$SystemUsers = @('admin')
)
$ErrorActionPreference = 'Stop'
$lab = @{
    Address = $Address
    User = $User
    RemoteDir = $RemoteDir
    Priority = $Priority
    Kbus = $Kbus
    Fresh = $Fresh
    NewCertificate = $NewCertificate
    Background = -not $Foreground
    Autostart = $Autostart
    SystemUsers = $SystemUsers
}
& (Join-Path $PSScriptRoot 'procerion-pfc200-lab.ps1') @lab
