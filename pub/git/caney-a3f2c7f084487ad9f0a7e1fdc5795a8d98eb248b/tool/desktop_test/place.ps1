# Opens windows in places and moves them, and leaves windows open for the next start to open again (app/lib/place_check.dart),
# with the runner's main window and with one made in Dart. On a desktop of its own that is never shown: nothing of it is on the
# screen, it never has the keyboard, and no key, pointer, sound or clipboard is used. Passes when in every start every point held,
# and it ended by itself with exit code 0, but for the start that kills itself.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/place.ps1
param([string]$App)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\built_app.ps1"
. "$PSScriptRoot\own_desktop.ps1"
# The app starts with this: one that crashes asks nothing of the person at the screen.
Add-Type -Namespace CaneyPlace -Name Errors -MemberDefinition '[DllImport("kernel32.dll")] public static extern int SetErrorMode(int mode);'
$null = [CaneyPlace.Errors]::SetErrorMode(0x8003)
$folder = Join-Path $env:TEMP "caney-desktop-place-$PID"
New-Item -ItemType Directory $folder | Out-Null
$ok = $true
$env:CANEY_DESKTOP_PLACE = $folder
$said = Join-Path $folder 'place.txt'
$kept = Join-Path $folder 'last.json'
# The empty step is the places; the others are the windows of last time: each way of ending, then the start after it.
foreach ($main in @('runner', 'dart')) {
    $env:CANEY_DESKTOP_MAIN = if ($main -eq 'dart') { 'dart' } else { $null }
    foreach ($step in @('', 'quit', 'again', 'window', 'again', 'kill', 'again')) {
        Write-Output "--- main window: $main$(if ($step) { ", step: $step" })"
        if (Test-Path $said) { Remove-Item $said }
        if ($step -and $step -ne 'again' -and (Test-Path $kept)) { Remove-Item $kept }
        $env:CANEY_DESKTOP_PLACE_STEP = if ($step) { $step } else { $null }
        $run = Invoke-Hidden $App -Seconds 90
        $lines = @(if (Test-Path $said) { Get-Content $said })
        $lines
        Write-Output "exit code $($run.ExitCode); on the shown desktop: $($run.OnScreen); times it had the keyboard: $($run.HadKeyboard)"
        if (($lines -match '^FAIL') -or -not ($lines -contains 'done') -or ($run.ExitCode -ne 0 -and $step -ne 'kill') -or $null -eq $run.ExitCode -or $run.OnScreen -ne 0 -or $run.HadKeyboard -ne 0) { $ok = $false }
    }
}
Remove-Item -Recurse -Force $folder
if ($ok) { 'PASSED' } else { 'FAILED'; exit 1 }
