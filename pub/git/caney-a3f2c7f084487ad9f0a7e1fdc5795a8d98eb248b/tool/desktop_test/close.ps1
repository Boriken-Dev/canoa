# Runs the test app's windows that ask before they close (app/lib/close_check.dart), with the runner's own main window and with one
# made in Dart. Passes when every point holds and the app ends by itself with exit code 0.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/close.ps1 -Shown | -Hidden
#
#   -Shown       the app's windows are on the screen
#   -Hidden      they are on a desktop of their own that is never shown, which is looked at too. The runner's window is not tried there:
#                Windows puts windows of its own into the app, and Flutter's engine asks only the last window of a process
param([string]$App, [switch]$Hidden, [switch]$Shown)
$ErrorActionPreference = 'Stop'
if (-not $Shown -and -not $Hidden) { 'could not run: it opens windows on this screen. Start it with -Shown where that is wanted, or with -Hidden, which shows nothing.'; exit 2 }
. "$PSScriptRoot\built_app.ps1"
. "$PSScriptRoot\own_desktop.ps1"
$folder = Join-Path $env:TEMP "caney-desktop-close-$PID"
New-Item -ItemType Directory $folder | Out-Null
$ok = $true
foreach ($mode in $(if ($Hidden) { 'dart' } else { 'runner', 'dart' })) {
    Write-Output "--- the main window: $mode"
    $env:CANEY_DESKTOP_CLOSE = $folder
    $env:CANEY_DESKTOP_MAIN = $mode
    if ($Hidden) {
        $run = Invoke-Hidden $App -Seconds 60
        $code = $run.ExitCode
        Write-Output "on the shown desktop: $($run.OnScreen); times it had the keyboard: $($run.HadKeyboard)"
        if ($run.OnScreen -ne 0 -or $run.HadKeyboard -ne 0) { $ok = $false }
    } else {
        $process = Start-Process -FilePath $App -PassThru
        $null = $process.Handle
        if (-not $process.WaitForExit(60000)) { $process.Kill(); Write-Output 'FAIL: the app did not end' }
        $code = $process.ExitCode
    }
    $lines = Get-Content (Join-Path $folder 'close.txt')
    $lines
    Write-Output "exit code $code"
    if (($lines -match '^FAIL') -or -not ($lines -match 'the end:') -or $code -ne 0) { $ok = $false }
}
Remove-Item -Recurse -Force $folder
if ($ok) { 'PASSED' } else { 'FAILED'; exit 1 }
