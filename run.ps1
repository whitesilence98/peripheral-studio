# Launch the M1 slice: runtime in the background, GUI in the foreground.
# Ctrl+C or closing the window stops the GUI; the runtime keeps running until
# you run: Get-Process peripheral-runtime | Stop-Process
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'target\release'

$runtime = Start-Process -FilePath (Join-Path $exe 'peripheral-runtime.exe') -PassThru -NoNewWindow
Start-Sleep -Seconds 2
& (Join-Path $exe 'peripheral-desktop.exe')

if (-not $runtime.HasExited) { $runtime | Stop-Process }
