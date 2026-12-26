# The clipboard of every kind on Windows, between the test app (app/lib/clipboard_check.dart) and this script as the other program, which
# copies and pastes through OLE (System.Windows.Forms).
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   Start-Process powershell "-NoExit -ExecutionPolicy Bypass -File tool/desktop_test/clipboard.ps1"        (or with -App PATH)
#
# It uses the clipboard of the person who starts it, and is for them to start. It says what is on the clipboard by its formats, asks before
# it goes on, and puts back at the end what was there, also after Ctrl+C; formats it cannot keep are named before the question. With
# private contents there it ends and touches nothing. Texts of the test stay in the clipboard history (Windows+V), all but "never kept",
# which it asks about. A window of the app is on the screen meanwhile. About three minutes. (A window station of its own would leave the
# clipboard alone, but Windows opens no clipboard there.) Its output goes to the console, in no pipe or file.
#
# Prints a line a check, with nothing of what was read, then `DONE passed P failed F`; exit code 1 when anything failed, 2 when it could
# not run.
param(
    [string]$App = "$PSScriptRoot\app\build\windows\arm64\runner\Release\caney_desktop_test.exe"
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $App)) { "no app at ${App}: build it first (see the top of this script)"; exit 2 }
# PowerShell kills a program in a pipe at Ctrl+C, before it could put anything back.
if ([Console]::IsOutputRedirected) { 'start this in a console, with its output in no pipe or file: Ctrl+C would lose what is on your clipboard'; exit 2 }

$folder = Join-Path $env:TEMP "caney-clipboard-$PID"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace Caney -Name User -MemberDefinition @'
[DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
[DllImport("user32.dll")] public static extern IntPtr GetOpenClipboardWindow();
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
'@
$clip = [System.Windows.Forms.Clipboard]
$heard = Join-Path $folder 'heard.txt'
$commands = Join-Path $folder 'commands.txt'
$script:passed = 0
$script:failed = 0
$script:mark = 0
$process = $null

# What this prints into may be gone after Ctrl+C: that does not keep the clipboard from being put back.
function Say([string]$line) {
    try { Write-Host $line } catch { }
}
# With the time it took, where that is what failed.
function Check([string]$name, [bool]$ok, $ms = $null) {
    if ($ok) { $script:passed++; Say "PASS $name" } else { $script:failed++; Say "FAIL $name$(if ($null -ne $ms) { " ($ms ms)" })" }
}
function Read-Heard {
    if (-not (Test-Path -LiteralPath $heard)) { return @() }
    $stream = [IO.File]::Open($heard, 'Open', 'Read', 'ReadWrite')
    try { return @(([IO.StreamReader]::new($stream)).ReadToEnd().Split("`n") | Where-Object { $_ }) } finally { $stream.Dispose() }
}
function Get-Answer([string]$question) {
    Say "$question (y or n, then Enter)"
    return "$([Console]::In.ReadLine())".Trim()
}
function Get-New { return @(Read-Heard | Select-Object -Skip $script:mark) }
# Waits for a line of the app's since the mark that matches, and gives it.
function Wait-Line([string]$want, [double]$seconds = 5) {
    $until = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $until) {
        $found = @(Get-New | Where-Object { $_ -match $want })
        if ($found.Count) { return $found[-1] }
        Start-Sleep -Milliseconds 50
    }
    return ''
}
function Set-Mark { $script:mark = @(Read-Heard).Count }
function Send-Command([string]$line) { [IO.File]::AppendAllText($commands, "$line`n") }
function Ask([string]$line, [string]$want, [double]$seconds = 5) {
    Set-Mark
    Send-Command $line
    return Wait-Line $want $seconds
}
function Start-App {
    Remove-Item -LiteralPath $heard, $commands -ErrorAction SilentlyContinue
    $script:mark = 0
    $start = [Diagnostics.ProcessStartInfo]::new($App)
    $start.UseShellExecute = $false
    $start.EnvironmentVariables['CANEY_DESKTOP_CLIPBOARD'] = $folder
    $start.EnvironmentVariables['CANEY_DESKTOP_MAIN'] = 'dart'
    $script:process = [Diagnostics.Process]::Start($start)
    if ((Wait-Line '^ready$' 30) -eq '') { throw 'the app did not start' }
}
# What another program puts there: a table of formats, marks as bytes.
function Copy-As([hashtable]$formats) {
    $data = [System.Windows.Forms.DataObject]::new()
    foreach ($format in $formats.Keys) {
        $value = $formats[$format]
        if ($value -is [byte[]]) { $value = [IO.MemoryStream]::new($value) }
        $data.SetData($format, $false, $value)
    }
    $clip::SetDataObject($data, $true, 20, 100)
}
function Measure-Paste([scriptblock]$paste) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $value = try { & $paste } catch { "threw $($_.Exception.GetType().Name)" }
    return @{ value = $value; ms = $watch.ElapsedMilliseconds }
}
function Get-Png {
    $stream = $clip::GetData('PNG')
    if ($stream -isnot [IO.MemoryStream]) { return $null }
    return , $stream.ToArray()
}

# The clipboard as it is: its number, which another copy changes, and who holds it open.
function Get-Number { return [Caney.User]::GetClipboardSequenceNumber() }
function Get-Holder {
    $id = [uint32]0
    $null = [Caney.User]::GetWindowThreadProcessId([Caney.User]::GetOpenClipboardWindow(), [ref]$id)
    $name = if ($id) { (Get-Process -Id $id -ErrorAction SilentlyContinue).ProcessName }
    if ($name) { return $name } else { return 'another program' }
}
function Get-Formats { return @($clip::GetDataObject().GetFormats($false)) }
function Get-Format([string]$format) { return , $clip::GetDataObject().GetData($format, $false) }
function Clear-Clipboard { $clip::Clear() }

# Contents a password manager marks: their other formats are not read.
function Test-Private([string[]]$formats) {
    if ($formats -contains 'ExcludeClipboardContentFromMonitorProcessing' -or $formats -contains 'Clipboard Viewer Ignore') { return $true }
    foreach ($format in 'CanIncludeInClipboardHistory', 'CanUploadToCloudClipboard') {
        if ($formats -notcontains $format) { continue }
        $value = Get-Format $format
        if ($value -isnot [IO.MemoryStream] -or $value.Length -lt 4 -or [BitConverter]::ToInt32($value.ToArray(), 0) -eq 0) { return $true }
    }
    return $false
}
# What is there, by format, to put back: $kept, the names of the rest in $lost, and the clipboard's number.
function Save-Clipboard {
    # A program may give a format only as it is read, which changes the number: read until it stays.
    for ($round = 0; $round -lt 5; $round++) {
        $script:number = Get-Number
        $script:kept = @{}
        $script:lost = @()
        $formats = Get-Formats
        if (Test-Private $formats) { return 'private' }
        foreach ($format in $formats) {
            $value = try { Get-Format $format } catch { $null }
            if ($value -is [string] -or $value -is [string[]]) { $script:kept[$format] = $value }
            elseif ($value -is [IO.MemoryStream]) { $script:kept[$format] = $value.ToArray() }
            else { $script:lost += $format }
        }
        if ((Get-Number) -eq $script:number) { return 'saved' }
    }
    return 'changing'
}
function Restore-Clipboard {
    for ($try = 1; ; $try++) {
        try {
            if ($kept.Count) { Copy-As $kept } else { Clear-Clipboard }
            $there = Get-Formats
            $missing = @(@($kept.Keys) + $lost | Where-Object { $there -notcontains $_ })
            if ($missing.Count) { Say "What was on your clipboard is there again, but for: $($missing -join ', ')." }
            else { Say 'What was on your clipboard is there again.' }
            return
        } catch {
            Say "What was on your clipboard is not there yet: $(Get-Holder) holds the clipboard. Close that program, or wait."
        }
        $answer = Get-Answer 'Try again? With n, what was there is lost.'
        if ($answer -eq 'n') { Say 'What was on your clipboard is lost.'; return }
        # No answer at all: there is nobody to ask.
        if ($answer -eq '') {
            if ($try -ge 30) { Say 'What was on your clipboard is lost.'; return }
            [Threading.Thread]::Sleep(1000)
        }
    }
}

while ($true) {
    $state = try { Save-Clipboard } catch { 'closed' }
    if ($state -ne 'saved') {
        Say $(switch ($state) {
                'private' { 'What is on your clipboard is marked as private. Nothing was touched: copy something else, then start this again.' }
                'changing' { 'Your clipboard changes again and again. Nothing was touched.' }
                default { "Windows does not give this script the clipboard: $(Get-Holder) holds it. Nothing was touched." }
            })
        exit 2
    }
    Say "On your clipboard now: $(if ($kept.Count) { $kept.Keys -join ', ' } else { 'nothing' })."
    if ($lost.Count) { Say "These cannot be put back: $($lost -join ', ')." }
    Say 'Copy nothing until this is done: it would be lost, and noted in a temporary file.'
    Say 'Do not close this window before it is done; Ctrl+C ends it and puts your clipboard back.'
    if ((Get-Answer 'Go on?') -ne 'y') { exit 2 }
    if ((Get-Number) -eq $number) { break }
    Say 'Something was copied meanwhile. Looking again.'
}

$touched = $false
$ended = $false
$askHistory = $false
try {
    New-Item -ItemType Directory $folder | Out-Null
    Start-App
    Check 'the clipboard is watched' ((Ask 'watch' '^watching') -eq 'watching true')
    if ((Get-Number) -ne $number) { throw 'something was copied as the app started, and is still there: start this again' }

    Set-Mark
    $touched = $true
    Copy-As @{ UnicodeText = "caf$([char]0xE9)"; 'HTML Format' = "Version:0.9`r`nStartHTML:0000000055`r`nEndHTML:0000000064`r`n<b>x</b>`r`n" }
    $line = Wait-Line '^news'
    Check 'another program copies: told, with its kinds' ($line -eq 'news html,text')
    $line = Ask 'read' '^read'
    Check '... and read' ($line -match '^read text=caf%C3%A9 html=')
    $line = Ask 'read most=4' '^read'
    Check '... what is too large is left out and said' ($line -match 'large=.*text')

    $file = Join-Path $folder 'one file.txt'
    [IO.File]::WriteAllText($file, 'one')
    Set-Mark
    Copy-As @{ FileDrop = [string[]]@($file) }
    $line = Wait-Line '^news'
    Check 'files: told' ($line -eq 'news files')
    $line = Ask 'read' '^read'
    Check '... and read' ($line -eq "read files=$file")

    foreach ($mark in @(
            @('ExcludeClipboardContentFromMonitorProcessing', [byte[]](1)),
            @('Clipboard Viewer Ignore', [byte[]](1)),
            @('CanIncludeInClipboardHistory', [byte[]](0, 0, 0, 0)))) {
        Set-Mark
        Copy-As @{ UnicodeText = 'secret'; $mark[0] = $mark[1] }
        $line = Wait-Line '^news'
        Check "marked $($mark[0]): told as private" ($line -eq 'news text private')
        $line = Ask 'read' '^read'
        Check '... and not read' ($line -eq 'read private')
    }
    $line = Ask 'read private' '^read'
    Check '... unless asked for' ($line -eq 'read text=secret private')

    # This script's window owns what it copied with no copy left behind, and answers nothing while its thread sleeps.
    $data = [System.Windows.Forms.DataObject]::new('UnicodeText', 'slow')
    $clip::SetDataObject($data, $false, 20, 100)
    Set-Mark
    Send-Command 'read'
    [Threading.Thread]::Sleep(3000)
    Check 'the program that copied hangs: a read is refused, and does not wait for it' (@(Get-New) -contains 'read refused')
    Copy-As @{ UnicodeText = 'free again' }

    $line = Ask "write text=caf%C3%A9 html=%3Cb%3E%C3%B1%3C%2Fb%3E " '^wrote'
    Check 'a write' ($line -eq 'wrote -')
    $line = Wait-Line '^news'
    Check '... is told as the app''s own' ($line -eq 'news own')
    Check '... another program pastes its text' ($clip::GetText() -eq "caf$([char]0xE9)")
    $html = $clip::GetText([System.Windows.Forms.TextDataFormat]::Html)
    Check '... and its HTML' ($html -match '<!--StartFragment--><b>.+</b><!--EndFragment-->')

    foreach ($how in 'engine', 'caney') {
        $line = Ask "copy $how by%20$how" '^copied'
        Check "the app copies text by $how" ($line -eq 'copied true')
        $line = Ask 'read' '^read'
        Check '... and reads it' ($line -eq "read text=by%20$how")
    }

    # Both at once: the picture takes longer to be made ready.
    Set-Mark
    Send-Command "write picture=real:4000:3000`nwrite text=newer"
    $until = (Get-Date).AddSeconds(30)
    while ((Get-Date) -lt $until -and @(Get-New | Where-Object { $_ -match '^wrote' }).Count -lt 2) { Start-Sleep -Milliseconds 50 }
    $wrote = @(Get-New | Where-Object { $_ -match '^wrote' } | Sort-Object)
    Check 'a picture and then text at once: the picture is refused' (($wrote -join ',') -eq 'wrote -,wrote refused')
    $formats = @($clip::GetDataObject().GetFormats($false))
    Check '... and the text is there' ($clip::GetText() -eq 'newer' -and $formats -notcontains 'PNG')

    $askHistory = $true
    $null = Ask 'write text=never%20kept private' '^wrote'
    Start-Sleep -Milliseconds 700

    $size = 3000000
    $line = Ask "write text=ready picture=later:1500:$size" '^wrote'
    Check 'a picture for later' ($line -eq 'wrote -')
    $formats = @($clip::GetDataObject().GetFormats($false))
    Check '... is offered' ($formats -contains 'PNG')
    Check '... marked as not for the history or another computer' `
        (($formats -contains 'CanIncludeInClipboardHistory') -and ($formats -contains 'CanUploadToCloudClipboard'))
    Check '... the text beside it is there at once' ($clip::GetText() -eq 'ready')
    Start-Sleep -Milliseconds 500
    $asked = @(Get-New | Where-Object { $_ -match '^fetch' })
    # Another program that watches the clipboard may ask; Windows' own history does not, for the mark.
    Check '... and nobody has asked the app for the picture' ($asked.Count -eq 0)
    $got = Measure-Paste { , (Get-Png) }
    $bytes = [byte[]]@($got.value)
    Check '... a paste gets all of it, once it is there' ($bytes.Length -eq $size -and $bytes[1000] -eq 1000 % 251 -and $got.ms -ge 1300) $got.ms
    Say "NOTE a picture of $size bytes that takes 1500 ms: $($got.ms) ms"
    $got = Measure-Paste { , (Get-Png) }
    Check '... the next paste at once' (@($got.value).Length -eq $size -and $got.ms -lt 1300) $got.ms

    foreach ($how in 'throw', 'none') {
        $null = Ask "write text=later:$how" '^wrote'
        $got = Measure-Paste { $clip::GetText() }
        Check "a source of contents that fails ($how): the paste gets nothing" (-not $got.value -and $got.ms -lt 4000) $got.ms
        Check '... and the app goes on' ((Ask 'unwatch' '^unwatched') -ne '')
    }

    $null = Ask 'write text=later:200:x' '^wrote'
    Send-Command 'hang 16000'
    Start-Sleep -Milliseconds 300
    $got = Measure-Paste { $clip::GetText() }
    Check 'the app hangs: a paste gets nothing after ten seconds' (-not $got.value -and $got.ms -ge 9000 -and $got.ms -le 14000) `
        $got.ms
    $null = Wait-Line '^hung' 20

    $null = Ask 'write picture=later:200:5000' '^wrote'
    Send-Command 'hang 25000'
    Start-Sleep -Milliseconds 300
    # Format17 is CF_DIBV5.
    $got = Measure-Paste { $null -ne (Get-Png); $null -ne $clip::GetData('Format17') }
    Check '... and a program that asks for two formats waits no longer' `
        (("$($got.value)" -eq 'False False') -and $got.ms -ge 9000 -and $got.ms -le 14000) $got.ms
    $got = Measure-Paste { $null -ne (Get-Png) }
    Check '... the next paste does not wait at all' (("$($got.value)" -eq 'False') -and $got.ms -lt 3000) $got.ms
    $null = Wait-Line '^hung' 30
    Start-Sleep -Milliseconds 500
    $got = Measure-Paste { , (Get-Png) }
    Check '... and once the app goes on a paste gets it' (@($got.value).Length -eq 5000) $got.ms

    $line = Ask 'write text=ready html=later:8000:x' '^wrote'
    Send-Command 'quit 1500'
    Start-Sleep -Milliseconds 200
    $got = Measure-Paste { $clip::GetText([System.Windows.Forms.TextDataFormat]::Html) }
    Say "NOTE the app ends while a paste waits: $($got.ms) ms"
    Check 'the app ends while a paste waits: it gets nothing' (-not $got.value -or "$($got.value)" -like 'threw*')
    Check '... and the app has ended' ($process.WaitForExit(5000))
    Check '... what was not for later is still there' ($clip::GetText() -eq 'ready')

    Start-App
    $null = Ask 'write text=kept html=later:8000:x' '^wrote'
    $process.Kill()
    $process.WaitForExit()
    Check 'the app is killed: what was not for later is still there' ($clip::GetText() -eq 'kept')
    $got = Measure-Paste { $clip::GetText([System.Windows.Forms.TextDataFormat]::Html) }
    Check '... and the rest gives nothing, at once' (-not $got.value -and $got.ms -lt 4000) $got.ms
    $ended = $true
} catch {
    $ended = $true
    # An error of .NET's may name what it was given: its kind alone is said.
    $why = if ($_.Exception -is [Management.Automation.RuntimeException] -and $_.CategoryInfo.Category -eq 'OperationStopped') { "$_" } else { $_.Exception.GetType().Name }
    Check "the script reached its end (line $($_.InvocationInfo.ScriptLineNumber): $why)" $false
} finally {
    try {
        if ($process -and -not $process.HasExited) { $process.Kill(); $null = $process.WaitForExit(5000) }
    } catch {
        Say 'The test app did not end: close its window yourself.'
    }
    if ($touched) { Restore-Clipboard }
    try { Remove-Item -Recurse -Force -LiteralPath $folder } catch { Say "This could not be deleted, delete it yourself: $folder" }
    if ($ended -and $askHistory) {
        Check 'what is private is not kept in the clipboard history' ((Get-Answer 'Press Windows+V: is "never kept" in the list?') -eq 'n')
    }
    Say "DONE passed $script:passed failed $script:failed"
}
if ($script:failed) { exit 1 }
