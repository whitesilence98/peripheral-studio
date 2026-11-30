# The runtime on its own, in whatever console you run this from.
# It blocks until you press Ctrl+C or close the window, which is the point:
# the runtime is a long-lived process, not something a launcher owns.
#
# Use this when you want to watch the scan/connect log. Otherwise `run.ps1`
# opens this same thing for you.
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot

$cargo = Get-Command cargo -ErrorAction SilentlyContinue
$cargo = if ($cargo) { $cargo.Source } else { Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
# cargo writes progress to stderr; relax `Stop` for this call only.
$ErrorActionPreference = 'Continue'
& $cargo build --release -p peripheral-runtime --manifest-path (Join-Path $root 'Cargo.toml')
$built = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($built -ne 0) { exit $built }

Write-Host "runtime starting in this window; Ctrl+C to stop" -ForegroundColor DarkGray
& (Join-Path $root 'target\release\peripheral-runtime.exe')
