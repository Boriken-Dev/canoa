# Runs the test app's windows that ask before they close (app/lib/close_check.dart), with the runner's own main window and with one
# made in Dart. Passes when every point holds and the app ends by itself with exit code 0.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/close.ps1
param([string]$App = "$PSScriptRoot\app\build\windows\arm64\runner\Release\caney_desktop_test.exe")
$ErrorActionPreference = 'Stop'
$folder = Join-Path $env:TEMP "caney-desktop-close-$PID"
New-Item -ItemType Directory $folder | Out-Null
$ok = $true
foreach ($mode in @('runner', 'dart')) {
    Write-Output "--- the main window: $mode"
    $env:CANEY_DESKTOP_CLOSE = $folder
    $env:CANEY_DESKTOP_MAIN = $mode
    $process = Start-Process -FilePath $App -PassThru
    $null = $process.Handle
    if (-not $process.WaitForExit(60000)) { $process.Kill(); $ok = $false; Write-Output 'FAIL: the app did not end' }
    $lines = Get-Content (Join-Path $folder 'close.txt')
    $lines
    Write-Output "exit code $($process.ExitCode)"
    if (($lines -match '^FAIL') -or -not ($lines -match 'the end:') -or $process.ExitCode -ne 0) { $ok = $false }
}
Remove-Item -Recurse -Force $folder
if ($ok) { 'PASSED' } else { 'FAILED'; exit 1 }
