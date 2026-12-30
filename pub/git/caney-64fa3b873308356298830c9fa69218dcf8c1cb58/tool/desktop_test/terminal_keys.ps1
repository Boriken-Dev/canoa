# With a person at the keyboard, in under a minute: two terminals in two windows of the test app on Windows (app/lib/terminal_check.dart).
# It says what to type and reads what the program in each terminal was sent, through Windows' own keyboard and the engine's text input,
# which no other test here has. It sends no key itself.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   Start-Process powershell "-NoExit -ExecutionPolicy Bypass -File tool/desktop_test/terminal_keys.ps1 -Shown"        (or with -App PATH)
#
# It uses the clipboard of the person who starts it, and asks first (kept_clipboard.ps1): a word of its own is there from the first step
# on, so that no key pressed by mistake pastes what was there, and at the end that is put back, also after Ctrl+C. What is typed or
# pasted is neither printed nor written down unless it is what was asked for. Its output goes to the console, in no pipe or file.
#
# Prints a line a step, then PASSED or FAILED; exit code 1 when anything failed, 2 when it could not run.
param(
    [string]$App,
    [int]$Seconds = 180,
    [switch]$Shown
)
$ErrorActionPreference = 'Stop'
if (-not $Shown) { 'could not run: it opens windows on this screen. Start it with -Shown where that is wanted.'; exit 2 }
. "$PSScriptRoot\built_app.ps1"
if ([Console]::IsOutputRedirected) { 'start this in a console, with its output in no pipe or file: Ctrl+C would lose what is on your clipboard'; exit 2 }
. "$PSScriptRoot\kept_clipboard.ps1"

$folder = Join-Path $env:TEMP "caney-terminal-keys-$PID"
$heard = Join-Path $folder 'heard.txt'
$commands = Join-Path $folder 'commands.txt'
$script:failed = @()
$process = $null

function Read-Heard {
    if (-not (Test-Path -LiteralPath $heard)) { return @() }
    $stream = [IO.File]::Open($heard, 'Open', 'Read', 'ReadWrite')
    try { return @(([IO.StreamReader]::new($stream)).ReadToEnd().Split("`n") | Where-Object { $_ }) } finally { $stream.Dispose() }
}

# Says what to do and waits until the program in $view was sent $want, as JSON; 30 seconds at most.
function Step([string]$do, [int]$view, [string]$want) {
    $mark = @(Read-Heard).Count
    [IO.File]::AppendAllText($commands, "fresh $want`n")
    Say "`n>> $do"
    $until = (Get-Date).AddSeconds(30)
    while ($true) {
        $new = @(Read-Heard | Select-Object -Skip $mark)
        if ($new -ccontains "view $view typed $want") { Say 'pass'; return }
        if ($process.HasExited) { throw 'the app ended' }
        if ((Get-Date) -gt $end) { throw 'the time is up' }
        if ((Get-Date) -gt $until) {
            $got = if ($new -match ' typed something else$') { 'it was sent something else' } elseif ($new -match ' typed ') { 'it was sent a part of it' } else { 'it was sent nothing' }
            Say "FAIL: wanted $want, $got"
            $script:failed += $do
            return
        }
        Start-Sleep -Milliseconds 100
    }
}

Confirm-Clipboard
$end = (Get-Date).AddSeconds($Seconds)
$touched = $false
$ended = $false
try {
    New-Item -ItemType Directory $folder | Out-Null
    [IO.File]::WriteAllText($commands, '')
    $marker = @{ UnicodeText = 'not-what-was-copied'; CanIncludeInClipboardHistory = [byte[]](0, 0, 0, 0); CanUploadToCloudClipboard = [byte[]](0, 0, 0, 0) }
    if ((Get-Number) -ne $number) { throw 'something was copied meanwhile, and is still there: start this again' }
    $touched = $true
    # Before the app is there to paste into.
    Copy-As $marker
    $start = [Diagnostics.ProcessStartInfo]::new($App)
    $start.UseShellExecute = $false
    $start.EnvironmentVariables['CANEY_DESKTOP_CHECK'] = $folder
    $start.EnvironmentVariables['CANEY_DESKTOP_TERMINAL'] = '1'
    $process = [Diagnostics.Process]::Start($start)
    $until = (Get-Date).AddSeconds(30)
    while (-not (Test-Path -LiteralPath (Join-Path $folder 'views.json'))) {
        if ($process.HasExited -or (Get-Date) -gt $until) { throw 'the app did not start' }
        Start-Sleep -Milliseconds 100
    }
    $views = [IO.File]::ReadAllText((Join-Path $folder 'views.json')) | ConvertFrom-Json
    $main = ($views | Where-Object title -eq 'caney_desktop_test').view
    $second = ($views | Where-Object title -eq 'caney files').view
    Say 'Two windows are open. Each says at its top which view it is.'
    Step "Click in the window of view $main, type  hello  and press Enter" $main '"hello\r"'
    Step "Click in the window of view $second, type  world  and press Enter" $second '"world\r"'
    Step "Back in the window of view $main, type  again" $main '"again"'
    Step 'There, press Backspace and Ctrl+C' $main "`"$([char]0x7f)\u0003`""
    # A selection by mistake was copied by that Ctrl+C.
    Copy-As $marker
    Step 'Select the word  hello  with a double click, press Ctrl+C, then Ctrl+V' $main '"hello"'
    $ended = $true
} catch {
    $ended = $true
    # An error of .NET's may name what it was given: its kind alone is said.
    $why = if ($_.Exception -is [Management.Automation.RuntimeException] -and $_.CategoryInfo.Category -eq 'OperationStopped') { "$_" } else { $_.Exception.GetType().Name }
    Say "FAIL (line $($_.InvocationInfo.ScriptLineNumber)): $why"
    $script:failed += $why
} finally {
    if ($touched) { Restore-Clipboard }
    try {
        if ($process -and -not $process.HasExited) { $process.Kill(); $null = $process.WaitForExit(5000) }
    } catch {
        Say 'The test app did not end: close its window yourself.'
    }
    try { if (Test-Path -LiteralPath $folder) { Remove-Item -Recurse -Force -LiteralPath $folder } } catch { Say "This could not be deleted, delete it yourself: $folder" }
    foreach ($each in $script:failed) { Say "FAIL $each" }
    Say $(if ($script:failed.Count) { 'FAILED' } elseif ($ended) { 'PASSED' } else { 'STOPPED before its end' })
}
if ($script:failed.Count) { exit 1 }
