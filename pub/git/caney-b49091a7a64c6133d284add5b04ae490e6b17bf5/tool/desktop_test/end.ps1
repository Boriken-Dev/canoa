# Ends the test app (app/lib/end_check.dart) in each way an app ends, with one window and with two, for each kind of main window. Each time the
# process has to end by itself with exit code 0; a second window's `onClosed` has to have run, its size and that of a main window made in Dart have to be kept, and the secret the app
# copied has to be off the clipboard.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/end.ps1 -Shown | -Hidden [-Runs 1] [-Only 'runner*'] [-App PATH]
#
# Three minutes a run.
#
#   -Shown       it opens windows on the screen and empties the clipboard of the person who starts it: for a computer nobody works at
#   -Hidden      for one somebody works at: the app runs on a desktop that is never shown, and copies no secret
param(
    [switch]$Hidden,
    [switch]$Shown,
    [string]$App,
    [int]$Runs = 1,
    [string]$Only = '*'
)
$ErrorActionPreference = 'Stop'
if (-not $Shown -and -not $Hidden) { 'could not run: it opens windows on this screen. Start it with -Shown where that is wanted, or with -Hidden, which shows nothing.'; exit 2 }
. "$PSScriptRoot\built_app.ps1"
Add-Type -AssemblyName System.Windows.Forms
if ($Hidden) {
    . "$PSScriptRoot\own_desktop.ps1"
    $env:CANEY_DESKTOP_END_SECRET = 'none'
    $desktop = [CaneyDesktop]::NewDesktop("caney-end-$PID")
}
$passed = 0; $failed = 0
foreach ($run in 1..$Runs) {
    foreach ($main in 'runner', 'dart', 'stock') {
        foreach ($how in 'close', 'close alone', 'quit', 'quit alone', 'quit hidden', 'ask', 'ask alone', 'ask hidden', 'quitApp', 'quitApp alone', 'quitApp hidden', 'pressed', 'pressed alone', 'stuck alone', 'session', 'session alone') {
            $name = "$main, $how"
            if ($name -notlike $Only) { continue }
            # The stock runner's window has no last work.
            if ($main -eq 'runner' -and $how -match '^(pressed|stuck|session)') { continue }
            $folder = Join-Path $env:TEMP "caney-end-$PID-$run-$main-$($how -replace ' ', '-')"
            $null = New-Item -ItemType Directory $folder
            $env:CANEY_DESKTOP_END = $folder
            $env:CANEY_DESKTOP_END_HOW = $how
            $env:CANEY_DESKTOP_MAIN = $main
            if (-not $Hidden) { [System.Windows.Forms.Clipboard]::Clear() }
            $process = if ($Hidden) { Get-Process -Id ([CaneyDesktop]::Start($App, "caney-end-$PID")) } else { Start-Process -FilePath $App -PassThru }
            $null = $process.Handle
            $wrong = @()
            if (-not $process.WaitForExit(60000)) { $process.Kill(); $wrong += 'the process did not end' }
            elseif ($process.ExitCode -ne 0) { $wrong += 'exit code 0x{0:X8}' -f $process.ExitCode }
            $said = @(Get-Content (Join-Path $folder 'end.txt') -ErrorAction Ignore)
            if (($said -like 'FAIL*') -or ($said -notcontains 'ends')) { $wrong += 'it did not come to its end' }
            # `exitApplication(AppExitType.required)` asks nobody.
            $begun = if ($main -eq 'runner' -or $how -like 'quit' -or $how -like 'quit *') { 0 } else { 1 }
            $done = if ($how -like 'stuck*') { 0 } else { $begun }
            if (@($said -eq 'last work begins').Count -ne $begun -or @($said -eq 'last work').Count -ne $done) { $wrong += 'its last work was not done as it has to be' }
            # A string where there is no file too: PowerShell compares nothing with nothing, and finds no difference.
            $kept = [string](Get-Content (Join-Path $folder 'places.json') -Raw -ErrorAction Ignore)
            # A size of the last half second: a required exit, and the stock runner's own closing with another window open, wait for no store.
            $lost = @()
            if ($main -ne 'runner' -and ($kept -notlike '*"main":{"size":*' -or $kept -match '"main":\{"size":\[500')) { $lost += "the main window's size was not kept" }
            if ($how -notlike '*alone*') {
                if ($said -notcontains 'the second window closed') { $wrong += 'onClosed did not run' }
                if ($kept -notlike '*"second"*440*') { $lost += "the second window's size was not kept" }
            }
            if (-not ($how -match '^quit( |$)' -or "$main, $how" -eq 'runner, close')) { $wrong += $lost; $lost = @() }
            if (-not $Hidden -and [System.Windows.Forms.Clipboard]::ContainsText()) { $wrong += 'the secret is on the clipboard' }
            if ($wrong) { $failed++; "FAIL ${name}: $($wrong -join '; ') [$($said -join ' | ')]" } else { $passed++; "ok   ${name} [$($said -join ' | ')]$(if ($lost) { " NOTE: $($lost -join '; ')" })" }
            if (-not $Hidden) { [System.Windows.Forms.Clipboard]::Clear() }
            Remove-Item -Recurse -Force -LiteralPath $folder
        }
    }
}
Remove-Item Env:CANEY_DESKTOP_END, Env:CANEY_DESKTOP_END_HOW, Env:CANEY_DESKTOP_END_SECRET, Env:CANEY_DESKTOP_MAIN -ErrorAction Ignore
if ($Hidden) { $null = [CaneyDesktop]::CloseDesktop($desktop) }
"$passed passed, $failed failed"
if ($failed) { exit 1 }
