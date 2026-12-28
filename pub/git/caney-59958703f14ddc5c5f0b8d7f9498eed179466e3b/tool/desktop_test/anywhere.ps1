# Runs the test app with a key that works in every program and a quick window (app/lib/anywhere_check.dart), on a desktop of its own that is never
# shown. The keys are Ctrl+Alt+Shift+F24, which no keyboard here has: asked of Windows, never pressed, and let go within seconds. The press is a
# message put into the app's own queue. Of the start at sign-in it writes an entry in a registry key of its own, which no sign-in reads. A window there
# has no keyboard, so that the quick window takes it, gives it back and goes as it loses it is not judged. Three starts: with a main window made in
# Dart; with the runner's own, which is to be the app's only window again after a quick window, for its CloseGuard to be asked; and one that ends at
# once with its keys still its own.
# Passes when every point holds and each ends by itself.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/anywhere.ps1 [-NoHotkeyMessage]
#   -NoHotkeyMessage runs the shortcut's callback directly, with no key message sent.
param([string]$App, [switch]$NoHotkeyMessage)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\built_app.ps1"
. "$PSScriptRoot\own_desktop.ps1"
$ok = $true
$env:CANEY_DESKTOP_ANYWHERE_NO_HOTKEY_MESSAGE = if ($NoHotkeyMessage) { '1' } else { $null }
foreach ($mode in 'dart', 'runner', 'atonce') {
    "--- $mode"
    $folder = Join-Path $env:TEMP "caney-desktop-anywhere-$mode-$PID"
    New-Item -ItemType Directory $folder | Out-Null
    $env:CANEY_DESKTOP_ANYWHERE = $folder
    $env:CANEY_DESKTOP_MAIN = if ($mode -eq 'runner') { 'runner' } else { 'dart' }
    $env:CANEY_DESKTOP_ANYWHERE_HOW = $mode
    $script:between = 0
    $run = Invoke-Hidden $App -Seconds 90 -Watch {
        param($windows)
        # Before the first press, a quick window that is there was shown by its own first frame.
        if (-not (Test-Path "$folder\anywhere.txt") -or -not (Select-String -Quiet 'quick true' "$folder\anywhere.txt" -ErrorAction SilentlyContinue)) {
            if ($windows -match ': caney anywhere quick$') { $script:between++ }
        }
    }
    $lines = @(Get-Content "$folder\anywhere.txt" -ErrorAction SilentlyContinue)
    $lines
    "exit code $($run.ExitCode); seen before it was opened: $($script:between); on the shown desktop: $($run.OnScreen); times it had the keyboard: $($run.HadKeyboard)"
    Remove-Item -Recurse -Force $folder
    if (@($lines -match '^FAIL').Count -or -not ($lines -match '^the end:') -or $run.ExitCode -ne 0 -or $run.OnScreen -or $run.HadKeyboard -or $script:between) { $ok = $false }
}
if ($ok) { 'PASSED' } else { 'FAILED'; exit 1 }
