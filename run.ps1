# Launch the M1 slice: runtime in the background, GUI in the foreground.
# Ctrl+C or closing the window stops the GUI. A runtime that was already running
# is reused instead of failing on the taken pipe name.
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'target\release'

$runtime = if (Get-Process peripheral-runtime -ErrorAction SilentlyContinue) {
    $null
} else {
    Start-Process -FilePath (Join-Path $exe 'peripheral-runtime.exe') -PassThru -NoNewWindow
}
Start-Sleep -Seconds 1
& (Join-Path $exe 'peripheral-desktop.exe')

if ($runtime -and -not $runtime.HasExited) { $runtime | Stop-Process }
