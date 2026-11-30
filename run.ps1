# Build, then launch the dev slice: runtime in its own console window, GUI here.
# Closing the GUI window ends this script; the runtime window keeps its own log
# until you close it (or run.ps1 stops it on the way out).
$exe = Join-Path $PSScriptRoot 'target\release'

# Build first. Without this the script happily launches yesterday's exe.
$cargo = Get-Command cargo -ErrorAction SilentlyContinue
$cargo = if ($cargo) { $cargo.Source } else { Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
# cargo writes progress to stderr; under `$ErrorActionPreference = 'Stop'`
# PowerShell turns that into a terminating error, so relax it for this call only
# and trust the exit code instead.
$ErrorActionPreference = 'Continue'
& $cargo build --release --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
$built = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($built -ne 0) { exit $built }

# The runtime gets its own console window. Anything less (a shared console, or
# `-NoNewWindow`) ties its lifetime to this script, and a runtime that dies with
# its launcher leaves the GUI showing "Runtime not connected" with no way to
# recover short of restarting both.
Get-Process peripheral-runtime -ErrorAction SilentlyContinue | Stop-Process -Force
$runtime = Start-Process powershell -PassThru -ArgumentList @(
    '-NoProfile', '-ExecutionPolicy', 'Bypass',
    '-File', (Join-Path $PSScriptRoot 'runtime.ps1')
)
Start-Sleep -Seconds 2
if ($runtime.HasExited) {
    Write-Host "runtime window exited with code $($runtime.ExitCode)"
    exit 1
}

& (Join-Path $exe 'peripheral-desktop.exe')

if (-not $runtime.HasExited) { $runtime | Stop-Process }
