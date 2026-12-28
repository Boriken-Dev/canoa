# With a person at the keyboard: the system's keys, the pointer's lock and a picture as the pointer, in the test app on Windows
# (app/lib/input_check.dart). It says what to press, and reads from the app what came to it. It sends no key and no motion itself.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/remote_keys.ps1 -Shown
#
# While it runs the app holds Alt+Tab, Alt+F4, Ctrl+Esc and the Windows key when its first or second box has the focus. The way out is
# Ctrl+Alt+Shift+Escape, a click on any other window, or Ctrl+Alt+Del. However it ends (-Seconds have passed, Ctrl+C here, a step
# that failed) the app is ended, which gives the keys back, and the pointer is put where it was.
param(
    [string]$App,
    [int]$Seconds = 300,
    [switch]$Shown
)
$ErrorActionPreference = 'Stop'
if (-not $Shown) { 'could not run: it opens windows on this screen. Start it with -Shown where that is wanted.'; exit 2 }
. "$PSScriptRoot\built_app.ps1"
Add-Type -AssemblyName System.Windows.Forms
$pointer = [System.Windows.Forms.Cursor]::Position
$folder = Join-Path $env:TEMP "caney-remote-keys-$PID"
New-Item -ItemType Directory $folder | Out-Null
$heard = Join-Path $folder 'heard.txt'
$commands = Join-Path $folder 'commands.txt'
Set-Content -Path $commands -Value '' -NoNewline
$end = (Get-Date).AddSeconds($Seconds)
$script:mark = 0
$failed = @()

function Read-Heard {
    if (-not (Test-Path $heard)) { return @() }
    # The app may be writing it.
    $stream = [IO.File]::Open($heard, 'Open', 'Read', 'ReadWrite')
    try { return @(([IO.StreamReader]::new($stream)).ReadToEnd().Split("`n") | Where-Object { $_ }) } finally { $stream.Dispose() }
}
function Send-Command([string]$line) { [IO.File]::AppendAllText($commands, "$line`n") }

# Says what to do and waits until the app has heard every one of $want, 40 seconds at most.
# [want] is heard in its order.
function Step([string]$do, [string[]]$want) {
    $script:mark = (Read-Heard).Count
    Write-Host "`n>> $do" -ForegroundColor Cyan
    $until = (Get-Date).AddSeconds(40)
    while ($true) {
        $new = @(Read-Heard | Select-Object -Skip $script:mark)
        $missing = @($want)
        foreach ($line in $new) { if ($missing.Count -gt 0 -and $line -match $missing[0]) { $missing = @($missing | Select-Object -Skip 1) } }
        if ($missing.Count -eq 0) { Write-Host 'pass' -ForegroundColor Green; return }
        if ($process.HasExited) { throw 'the app ended' }
        if ((Get-Date) -gt $end) { throw 'the time is up' }
        if ((Get-Date) -gt $until) {
            Write-Host "FAIL: not heard: $($missing -join ', ')" -ForegroundColor Red
            $script:failed += $do
            return
        }
        Start-Sleep -Milliseconds 100
    }
}

$questions = @()
$process = $null
try {
    $env:CANEY_DESKTOP_CHECK = $folder
    $env:CANEY_DESKTOP_INPUT = '1'
    $env:CANEY_DESKTOP_WINDOWS = 'one'
    $process = Start-Process -FilePath $App -PassThru
    $null = $process.Handle
    Step 'The app starts (nothing to do)' 'reported'
    Step 'Click the first box' 'keys held'
    Step 'Press and let go of the Windows key: the Start menu must stay closed' 'down Meta Left', 'up Meta Left'
    Step 'Press Alt+Tab: no other window must come' 'down Tab', 'up Tab'
    Step 'Press A: it must come to the app, and not be lost to a menu' '^view \d+ down A$'
    Step 'Press and let go of Alt alone, then press B' 'up Alt', '^view \d+ down B$'
    Step 'Press Alt+F4: the window must stay' 'down F4', 'up F4'
    Step 'Press Ctrl+Esc: the Start menu must stay closed' 'down Escape', 'up Escape'
    Step 'Press Windows+D: the desktop must not come' 'down Meta Left', 'down D'
    Step 'Press Ctrl+Alt+Shift+Escape, the way out' 'keys free'
    $questions += 'After the way out: did nothing of the above reach Windows (Start, another window, the desktop)?'
    Write-Host "`n>> Press the Windows key twice: Start must open and close" -ForegroundColor Cyan
    Start-Sleep -Seconds 8
    $questions += 'After the way out: did the Windows key open Start?'
    # The keys may be held already: the app has them again as its window comes back from Start.
    Step 'Click the first box, then the last one, then the first again' 'keys free', 'keys held'
    Step 'Press Alt+F4 once more' 'down F4'
    Send-Command 'hang 10'
    Write-Host "`n>> The app hangs now for 10 seconds. Press the Windows key: Start must open within about a second" -ForegroundColor Cyan
    Start-Sleep -Seconds 11
    $questions += 'While the app hung: did the Windows key open Start?'
    Step 'Click the first box, then another window, then the first box again' 'keys free', 'keys held'
    Step 'Click the second box: the pointer goes' 'locked true'
    Step 'Move the mouse far to one side, further than the screen is wide' 'motion'
    Step 'Press Ctrl+Alt+Shift+Escape' 'locked false'
    $questions += 'Did the pointer come back where it was clicked, and move as ever?'
    Send-Command 'picture red'
    Step 'Move over the third box: the pointer is a small red square, sharp, hot at its left upper corner' 'hover'
    Start-Sleep -Seconds 4
    Send-Command 'picture blue'
    Start-Sleep -Seconds 3
    $questions += 'Was the pointer a red square and then a blue one over the third box, and an arrow outside it?'
    Step 'Click the first box: the app is ended with the keys held' 'keys held'
    $process.Kill()
    $process.WaitForExit()
    Write-Host "`n>> Press the Windows key and Alt+Tab: both must be Windows' own again" -ForegroundColor Cyan
    Start-Sleep -Seconds 8
    $questions += 'With the app ended: were the keys back?'
} catch {
    Write-Host "FAIL: $_" -ForegroundColor Red
    $failed += "$_"
} finally {
    if ($process -and -not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
    [System.Windows.Forms.Cursor]::Position = $pointer
    'CANEY_DESKTOP_CHECK', 'CANEY_DESKTOP_INPUT', 'CANEY_DESKTOP_WINDOWS' | ForEach-Object { Remove-Item "env:$_" -ErrorAction SilentlyContinue }
    Remove-Item -Recurse -Force -LiteralPath $folder
}
Write-Host ''
foreach ($question in $questions) {
    if ((Read-Host "$question (y/n)") -ne 'y') { $failed += $question }
}
Write-Host "`nBy hand, when it suits, since it may lock the session: click the first box and press Windows+L."
if ($failed.Count -eq 0) { 'PASSED' } else { $failed | ForEach-Object { "FAIL $_" }; 'FAILED'; exit 1 }
