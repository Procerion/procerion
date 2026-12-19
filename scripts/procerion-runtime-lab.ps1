# Starts the Procerion runtime on this PC with the control port on 127.0.0.1:7400 (plaintext,
# loopback only), for lab tests with Studio. The runtime starts empty, or with the program
# deployed last, and takes programs from Studio. -Fresh removes deployed programs first.
# The password is asked for and passed to the runtime in its environment only; it is never
# written to a file or shown.
param([switch]$Fresh)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$lab = Join-Path $projectRoot 'target/procerion-runtime-lab'
Push-Location $projectRoot
try {
    cargo build --release --locked -p procerion-runtime
    if ($LASTEXITCODE -ne 0) { throw 'Bygging av runtimen feilet.' }
    New-Item -ItemType Directory -Path $lab -Force | Out-Null
    $programs = Join-Path $lab 'programs'
    if ($Fresh -and (Test-Path -LiteralPath $programs)) { Remove-Item -LiteralPath $programs -Recurse -Force }
    @'
{
  "programs_dir": "programs",
  "io": { "kind": "simulated" },
  "control": { "listen": "127.0.0.1:7400", "plaintext_loopback": true }
}
'@ | Set-Content -LiteralPath (Join-Path $lab 'runtime.json') -Encoding utf8
    if (-not $env:PROCERION_RUNTIME_USER) { $env:PROCERION_RUNTIME_USER = 'lab' }
    $askedForPassword = -not $env:PROCERION_RUNTIME_PASSWORD
    if ($askedForPassword) {
        $secure = Read-Host -AsSecureString "Velg passord for brukeren $($env:PROCERION_RUNTIME_USER)"
        $env:PROCERION_RUNTIME_PASSWORD = [System.Net.NetworkCredential]::new('', $secure).Password
    }
    Write-Output "The runtime starts. Connect from Studio with 'Procerion Runtime - local test' (tcp://127.0.0.1:7400), user $($env:PROCERION_RUNTIME_USER). Build and upload from Studio. Stop with Ctrl+C."
    try {
        & (Join-Path $projectRoot 'target/release/procerion-runtime.exe') --config (Join-Path $lab 'runtime.json')
    } finally {
        if ($askedForPassword) { Remove-Item Env:PROCERION_RUNTIME_PASSWORD -ErrorAction SilentlyContinue }
    }
} finally { Pop-Location }
