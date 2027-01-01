# Runs the test app as one that lives on with no window (app/lib/life_check.dart): started with its window, with none, with one that is hidden
# before its first frame, and, where the person could not get a hidden one back, with none where it was maximised last and with one that is hidden
# before its first frame, which minimises it; one whose end is refused before it quits; and one that is minimised as a person does, with
# `minimizeHides` off and on, and has its closing set while it runs. On a desktop of its own that is never shown: nothing
# of it is on the screen, and it never has the keyboard, so whether the system lets it come to the front is not judged. Passes when every point holds, no window was there for a moment, and it ends by itself with exit code 0.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/life.ps1
param([string]$App)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\built_app.ps1"
. "$PSScriptRoot\own_desktop.ps1"
$folder = Join-Path $env:TEMP "caney-desktop-life-$PID"
New-Item -ItemType Directory $folder | Out-Null
$ok = $true
$env:CANEY_DESKTOP_LIFE = $folder
$env:CANEY_DESKTOP_MAIN = 'dart'
$said = Join-Path $folder 'life.txt'
foreach ($mode in @('window', 'none', 'early', 'kept', 'away', 'refused', 'minimize')) {
    Write-Output "--- started with: $mode"
    if (Test-Path $said) { Remove-Item $said }
    $env:CANEY_DESKTOP_LIFE_START = $mode
    $script:early = @(); $script:looks = 0
    $run = Invoke-Hidden $App -Seconds 60 -Watch {
        param($windows)
        if (-not (Test-Path $said) -or (Get-Item $said).Length -eq 0) { $script:looks++; $script:early = @($script:early + $windows | Select-Object -Unique) }
    }
    $lines = @(Get-Content $said)
    $lines
    Write-Output "exit code $($run.ExitCode); shown until it said the first point, in $($script:looks) looks: $($script:early -join ' | '); on the shown desktop: $($run.OnScreen); times it had the keyboard: $($run.HadKeyboard)"
    if (($lines -match '^FAIL') -or -not ($lines -match 'the end:') -or -not ($lines -match 'last work') -or $run.ExitCode -ne 0 -or $run.OnScreen -ne 0 -or $run.HadKeyboard -ne 0) { $ok = $false }
    # A window that is there is the app's own to say; that none was there for a moment is seen from here alone.
    if ($mode -notin 'window', 'away', 'refused', 'minimize') {
        if ($script:looks -lt 10) { $ok = $false; Write-Output 'FAIL: it was hardly looked at before that point, on a busy computer: run it again' }
        if ($script:early -match ': caney life main$') { $ok = $false; Write-Output 'FAIL: the main window was there' }
    }
}
Remove-Item -Recurse -Force $folder
if ($ok) { 'PASSED' } else { 'FAILED'; exit 1 }
