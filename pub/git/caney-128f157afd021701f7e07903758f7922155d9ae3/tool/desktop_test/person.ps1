# With a person at the keyboard, in about a minute: what the test app on Windows (app/lib/person_check.dart) is told as the screen is really
# locked and unlocked. The person does both; this script locks nothing, sends no input, and changes no setting.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/person.ps1 -Shown | -Play | -Log PATH        (and -App PATH for another build)
#
# A small window of the app says what to do; it does not take the keyboard. Meanwhile the app writes down, with times, what
# `personHere` tells and `WhenAway` calls, how long nobody touched the computer before, behind and after the lock, and how `readClipboard`
# answers there: whether it reads or is refused, never a content, and nothing is written to the clipboard. All of it is printed at the end.
#
#   -Sleep       afterwards the same with a sleep, which takes the network from everything else on the computer
#   -Play        nobody is needed: messages to the app's own hidden window stand for the lock (with -Sleep, for the sleep too). The app
#                runs on a desktop of its own that is never shown, so nothing of it is on the screen and it can have no keyboard; that is
#                looked at too. Windows knows of no lock then: how long nobody touched it, and the clipboard, are not judged.
#   -Log PATH    only judges what an earlier run printed or wrote
#
# Prints a line a check, then `DONE passed P failed F`; exit code 1 when anything failed, 2 when it could not run or was not wanted.
param(
    [string]$App,
    [switch]$Sleep,
    [switch]$Play,
    [string]$Log,
    [switch]$Shown
)
$ErrorActionPreference = 'Stop'
if (-not $Shown -and -not $Play -and -not $Log) { 'could not run: it opens windows on this screen. Start it with -Shown where that is wanted, or with -Play, which shows nothing.'; exit 2 }
$script:passed = 0
$script:failed = 0

# To the console and not by PowerShell's own ways: after Ctrl+C the first word said by those ends a `finally`.
function Say([string]$line) { try { [Console]::WriteLine($line) } catch { } }
function Check([string]$name, [bool]$ok) {
    if ($ok) { $script:passed++; Say "PASS $name" } else { $script:failed++; Say "FAIL $name" }
}

# A line of the app's: when, and what.
function Read-Lines([string]$path) {
    if (-not (Test-Path -LiteralPath $path)) { return @() }
    $stream = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite')
    try { $text = ([IO.StreamReader]::new($stream)).ReadToEnd() } finally { $stream.Dispose() }
    return @($text.Split("`n") | Where-Object { $_ -match '^\s*(\d{4}-\d\d-\d\dT[\d:.]+) (.+?)\s*$' } | ForEach-Object {
            $null = $_ -match '^\s*(\S+) (.+?)\s*$'
            [pscustomobject]@{ At = [datetime]::Parse($Matches[1], [Globalization.CultureInfo]::InvariantCulture); Text = $Matches[2] }
        })
}
# Where the first line is that matches, -1 for none.
function Find-Line($lines, [string]$want) {
    for ($at = 0; $at -lt $lines.Count; $at++) { if ($lines[$at].Text -match $want) { return $at } }
    return -1
}
function Join-Lines($lines, [string]$want) { return (@($lines | Where-Object { $_.Text -match $want } | ForEach-Object { $_.Text }) -join ', ') }
function Get-Untouched($line) { if ($line.Text -match '^untouched (\d+) ') { return [long]$Matches[1] } }
function Get-Slice($lines, [int]$from, [int]$to) { if ($to -gt $from) { return @($lines[$from..($to - 1)]) } else { return @() } }

function Test-Lock($lines, [bool]$played) {
    $locked = Find-Line $lines '^told locked$'
    $unlocked = Find-Line $lines '^told unlocked$'
    Check 'the lock and the unlocking are told, once each and in order' ((Join-Lines $lines '^told (un)?locked$') -eq 'told locked, told unlocked')
    Check 'WhenAway calls away at the lock and back, once each' ((Join-Lines $lines '^called ') -eq 'called away locked, called back')
    $back = Find-Line $lines '^called back$'
    Check '... and nothing says back before the unlocking' ($unlocked -ge 0 -and $back -gt $unlocked)
    $others = Join-Lines $lines '^told (sleeping|woke)$'
    if ($others) { Say "NOTE told besides: $others" }
    $reach = @($lines | Where-Object { $_.Text -match '^reach ' })
    Check 'reach says before, behind and after the lock that all of it can be told' `
        ($reach.Count -ge 3 -and -not @($reach | Where-Object { $_.Text -ne 'reach computer true true' }).Count)
    Check 'untouchedFor always has an answer' (-not (Join-Lines $lines '^untouched - '))
    if ($locked -lt 0 -or $unlocked -le $locked) { return }

    $before = Get-Slice $lines 0 $locked
    $behind = Get-Slice $lines $locked $unlocked
    $after = Get-Slice $lines $unlocked $lines.Count
    $seconds = ($lines[$unlocked].At - $lines[$locked].At).TotalSeconds
    Say ('NOTE locked for {0:n1} s' -f $seconds)
    foreach ($part in @(@('before', $before), @('behind', $behind), @('after', $after))) {
        $counts = @($part[1] | ForEach-Object { Get-Untouched $_ } | Where-Object { $null -ne $_ })
        Say "NOTE untouchedFor $($part[0]) the lock, in ms, each second: $($counts -join ' ')"
    }
    # The window that holds the clipboard is on the screen's desktop and cannot be asked from the other: always refused.
    if ($played) { return }
    foreach ($part in @(@('before', $before), @('behind', $behind), @('after', $after))) {
        Say "NOTE readClipboard $($part[0]) the lock: $((Join-Lines $part[1] '^clipboard ') -replace 'clipboard ')"
    }
    Check 'Windows itself says that the session was locked' ([bool](Join-Lines $behind '^untouched .* session locked$'))
    if ($seconds -lt 9) { Say 'NOTE that was less than ten seconds: too short to see what is counted behind the lock' }
    $anew = @($after | Where-Object { $count = Get-Untouched $_; $null -ne $count -and $count -lt 2000 })
    Check 'untouchedFor starts anew after the unlocking' ([bool]$anew.Count)
}

function Test-Sleep($lines) {
    Check 'the sleep and the waking are told, once each and in order' ((Join-Lines $lines '^told (sleeping|woke)$') -eq 'told sleeping, told woke')
    Check 'WhenAway calls away and back, once each' ((Join-Lines $lines '^called ') -match '^called away (sleeping|locked), called back$')
    $from = [Math]::Max((Find-Line $lines '^told sleeping$'), (Find-Line $lines '^told unlocked$'))
    $back = Find-Line $lines '^called back$'
    Check '... and back not before the person is' ($from -ge 0 -and $back -gt $from)
    Say "NOTE in order: $(Join-Lines $lines '^(told|called) ')"
    $asleep = @($lines | Where-Object { $_.Text -match '^told (sleeping|woke)$' })
    if ($asleep.Count -ge 2) { Say ('NOTE from sleeping to woke: {0:n1} s' -f ($asleep[1].At - $asleep[0].At).TotalSeconds) }
}

function Test-Lines($lines, [bool]$played, [bool]$slept) {
    $part = Find-Line $lines '^part sleep$'
    $end = if ($part -ge 0) { $part } else { $lines.Count }
    Test-Lock (Get-Slice $lines 0 $end) $played
    if (-not $slept) { return }
    Check 'the part of the sleep began' ($part -ge 0)
    if ($part -ge 0) { Test-Sleep (Get-Slice $lines $part $lines.Count) }
}

if ($Log) {
    $lines = Read-Lines $Log
    if (-not $lines.Count) { "nothing of the app's in $Log"; exit 2 }
    Test-Lines $lines ([bool]$Play) ([bool]$Sleep)
    Say "DONE passed $script:passed failed $script:failed"
    if ($script:failed) { exit 1 }
    exit 0
}

. "$PSScriptRoot\own_desktop.ps1"
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class CaneyPerson {
    delegate bool Each(IntPtr window, IntPtr data);

    [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(int thread);
    [DllImport("kernel32.dll")] static extern int GetCurrentThreadId();
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop, Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("wtsapi32.dll")] static extern bool WTSQuerySessionInformationW(IntPtr server, int session, int what, out IntPtr answer, out int length);
    [DllImport("wtsapi32.dll")] static extern void WTSFreeMemory(IntPtr memory);

    /// How many windows of the process can be seen on a desktop; zero is the one of this script, on the screen.
    public static int Seen(IntPtr desktop, int process) {
        int seen = 0;
        if (desktop == IntPtr.Zero) desktop = GetThreadDesktop(GetCurrentThreadId());
        EnumDesktopWindows(desktop, delegate (IntPtr window, IntPtr data) {
            int of;
            GetWindowThreadProcessId(window, out of);
            if (of == process && IsWindowVisible(window)) seen++;
            return true;
        }, IntPtr.Zero);
        return seen;
    }
    public static int InUse() {
        int process;
        GetWindowThreadProcessId(GetForegroundWindow(), out process);
        return process;
    }
    public static bool Locked() {
        IntPtr answer;
        int length;
        // WTS_CURRENT_SESSION, WTSSessionInfoEx: Level at 0, SessionFlags at 16, 0 for locked.
        if (!WTSQuerySessionInformationW(IntPtr.Zero, -1, 25, out answer, out length)) return false;
        try { return length >= 20 && Marshal.ReadInt32(answer) == 1 && Marshal.ReadInt32(answer, 16) == 0; } finally { WTSFreeMemory(answer); }
    }
}
'@

. "$PSScriptRoot\built_app.ps1"
if ([CaneyPerson]::Locked()) { 'skipped, the screen is locked'; exit 2 }
if (-not $Play) {
    Say 'A small window will say what to do: lock the screen with Windows+L, wait ten seconds, unlock it.'
    Say 'Nothing is locked for you, nothing is typed, and nothing on your clipboard is read or changed.'
    if ($Sleep) { Say 'Afterwards you put the computer to sleep: whatever uses the network on it now is cut off.' }
    Say 'Go on? (y or n, then Enter)'
    if ("$([Console]::In.ReadLine())".Trim() -ne 'y') { exit 2 }
}

$folder = Join-Path $env:TEMP "caney-person-check-$PID"
$heard = Join-Path $folder 'heard.txt'
$names = 'CANEY_DESKTOP_PERSON', 'CANEY_DESKTOP_PERSON_SLEEP', 'CANEY_DESKTOP_PERSON_PLAY'
$desktop = [IntPtr]::Zero
$alive = $null
$process = $null
$ended = $false
$script:looks = 0
$script:onScreen = 0
$script:inUse = 0
$script:onOwn = 0

function Watch-Window {
    $script:looks++
    if ([CaneyPerson]::Seen([IntPtr]::Zero, $process.Id)) { $script:onScreen++ }
    if ([CaneyPerson]::InUse() -eq $process.Id) { $script:inUse++ }
    if ($Play -and [CaneyPerson]::Seen($desktop, $process.Id)) { $script:onOwn++ }
}
# Waits for a line that matches, after the one that matches $after; the time goes by looks, since a clock goes on in a sleep.
function Wait-Line([string]$want, [double]$seconds, [string]$after = '') {
    for ($left = $seconds * 10; $left -gt 0; $left--) {
        $lines = Read-Lines $heard
        $from = if ($after) { (Find-Line $lines $after) + 1 } else { 0 }
        if (-not $after -or $from -gt 0) {
            if ((Find-Line (Get-Slice $lines $from $lines.Count) $want) -ge 0) { return }
        }
        if ($process.HasExited) { throw 'the app ended' }
        # For 3 s once it is there: afterwards a person may have clicked it.
        if ($Play -or $script:onScreen -lt 30) { Watch-Window }
        Start-Sleep -Milliseconds 100
    }
    throw "it did not come within $seconds s: $want"
}

try {
    New-Item -ItemType Directory $folder | Out-Null
    # The app ends once nobody holds this file, however this script ends.
    $alive = [IO.File]::Open((Join-Path $folder 'alive'), 'Create', 'Write', 'None')
    $env:CANEY_DESKTOP_PERSON = $folder
    if ($Sleep) { $env:CANEY_DESKTOP_PERSON_SLEEP = '1' }
    $name = $null
    if ($Play) {
        $env:CANEY_DESKTOP_PERSON_PLAY = if ($Sleep) { 'sleep' } else { 'lock' }
        $name = "caney-person-$PID"
        $desktop = [CaneyDesktop]::NewDesktop($name)
    }
    $process = Get-Process -Id ([CaneyDesktop]::Start($App, $name))
    $null = $process.Handle
    Wait-Line '^ready$' 30
    if (-not $Play) { Say "`n>> Press Windows+L, wait ten seconds, unlock, and move the mouse" }
    Wait-Line '^told locked$' 180
    Wait-Line '^told unlocked$' 600
    # Long enough for a word that comes twice, or late.
    for ($each = 0; $each -lt 60; $each++) { if ($Play) { Watch-Window }; Start-Sleep -Milliseconds 100 }
    if (-not $Play) { Wait-Line '^untouched \d{1,3} |^untouched 1\d{3} ' 30 '^told unlocked$' }
    if ($Sleep) {
        Wait-Line '^part sleep$' 30
        if (-not $Play) { Say "`n>> Now put the computer to sleep, wait ten seconds, wake it, unlock it, and move the mouse" }
        Wait-Line '^told sleeping$' 180 '^part sleep$'
        Wait-Line '^told woke$' 600 '^part sleep$'
        Wait-Line '^called back$' 180 '^part sleep$'
        Start-Sleep -Seconds 4
    }
    $ended = $true
} catch {
    $ended = $true
    Check "the script reached its end (line $($_.InvocationInfo.ScriptLineNumber): $_)" $false
} finally {
    if ($alive) { $alive.Dispose() }
    $code = $null
    try {
        if ($process) {
            if (-not $process.WaitForExit(5000)) { $process.Kill(); $null = $process.WaitForExit(5000) } else { $code = $process.ExitCode }
        }
    } catch { Say 'The test app did not end: close its window yourself.' }
    foreach ($each in $names) { Remove-Item "env:$each" -ErrorAction SilentlyContinue }
    if ($desktop -ne [IntPtr]::Zero) { $null = [CaneyDesktop]::CloseDesktop($desktop) }
    $lines = Read-Lines $heard
    Say "`nWhat the app wrote:"
    foreach ($line in $lines) { Say "  $($line.At.ToString('yyyy-MM-ddTHH:mm:ss.fff')) $($line.Text)" }
    Say ''
    try { if (Test-Path -LiteralPath $folder) { Remove-Item -Recurse -Force -LiteralPath $folder } } catch { Say "This could not be deleted, delete it yourself: $folder" }
}
if (-not $ended) { Say 'STOPPED before its end'; exit 1 }
if ($lines.Count) { Test-Lines $lines ([bool]$Play) ([bool]$Sleep) }
if ($Play) {
    Check "the app's window was on a desktop of its own ($script:onOwn of $script:looks looks), never on the screen's ($script:onScreen)" ($script:onOwn -gt 0 -and $script:onScreen -eq 0)
} else {
    Check "the app's window came up ($script:onScreen of $script:looks looks) and took no keyboard ($script:inUse)" ($script:onScreen -gt 0 -and $script:inUse -eq 0)
}
Check 'the app ended by itself, with exit code 0' ($code -eq 0)
Say "DONE passed $script:passed failed $script:failed"
if ($script:failed) { exit 1 }
