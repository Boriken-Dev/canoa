# Opens windows, and gives them other sizes, while frames are drawn (app/lib/opening_check.dart), one start of the test app for each
# case, with the runner's main window and with one made in Dart. On a desktop of its own that is never shown: nothing of it is on the
# screen, it never has the keyboard, and no key, pointer, sound or clipboard is used. Passes when in every start nothing was reported,
# the callbacks left in the frame ran, one window was made for the one asked for, and it ended by itself with exit code 0.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on; not --debug, which stops at an assertion first)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/opening.ps1
param([string]$App)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\built_app.ps1"
. "$PSScriptRoot\own_desktop.ps1"
# The app starts with this: one that crashes asks nothing of the person at the screen.
Add-Type -Namespace CaneyOpening -Name Errors -MemberDefinition '[DllImport("kernel32.dll")] public static extern int SetErrorMode(int mode);'
$null = [CaneyOpening.Errors]::SetErrorMode(0x8003)
$folder = Join-Path $env:TEMP "caney-desktop-opening-$PID"
New-Item -ItemType Directory $folder | Out-Null
$ok = $true
$env:CANEY_DESKTOP_OPENING = $folder
$said = Join-Path $folder 'opening.txt'
foreach ($main in @('runner', 'dart')) {
    $env:CANEY_DESKTOP_MAIN = if ($main -eq 'dart') { 'dart' } else { $null }
    foreach ($start in @('frame', 'later', 'build', 'click', 'size', 'quick')) {
        Write-Output "--- main window: $main, start: $start"
        if (Test-Path $said) { Remove-Item $said }
        $env:CANEY_DESKTOP_OPENING_START = $start
        $script:seen = @()
        $run = Invoke-Hidden $App -Seconds 40 -Watch {
            param($windows)
            $script:seen = @($script:seen + $windows | Select-Object -Unique)
        }
        $lines = @(if (Test-Path $said) { Get-Content $said })
        $lines
        Write-Output "exit code $($run.ExitCode); windows of the app on its desktop: $($script:seen -join ' | '); on the shown desktop: $($run.OnScreen); times it had the keyboard: $($run.HadKeyboard)"
        if (($lines -match '^FAIL') -or -not ($lines -contains 'done') -or $run.ExitCode -ne 0 -or $run.OnScreen -ne 0 -or $run.HadKeyboard -ne 0) { $ok = $false }
    }
}
Remove-Item -Recurse -Force $folder
if ($ok) { 'PASSED' } else { 'FAILED'; exit 1 }
