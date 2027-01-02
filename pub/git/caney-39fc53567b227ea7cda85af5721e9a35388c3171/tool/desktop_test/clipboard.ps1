# The clipboard of every kind on Windows, between the test app (app/lib/clipboard_check.dart) and this script as the other program, which
# copies and pastes through OLE (System.Windows.Forms).
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   Start-Process powershell "-NoExit -ExecutionPolicy Bypass -File tool/desktop_test/clipboard.ps1 -Shown"        (or with -App PATH)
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
    [string]$App,
    [switch]$Shown
)
$ErrorActionPreference = 'Stop'
if (-not $Shown) { 'could not run: it opens windows on this screen. Start it with -Shown where that is wanted.'; exit 2 }
. "$PSScriptRoot\built_app.ps1"
# PowerShell kills a program in a pipe at Ctrl+C, before it could put anything back.
if ([Console]::IsOutputRedirected) { 'start this in a console, with its output in no pipe or file: Ctrl+C would lose what is on your clipboard'; exit 2 }

. "$PSScriptRoot\kept_clipboard.ps1"

$folder = Join-Path $env:TEMP "caney-clipboard-$PID"
$heard = Join-Path $folder 'heard.txt'
$commands = Join-Path $folder 'commands.txt'
$script:passed = 0
$script:failed = 0
$script:mark = 0
$process = $null

# With the time it took, where that is what failed.
function Check([string]$name, [bool]$ok, $ms = $null) {
    if ($ok) { $script:passed++; Say "PASS $name" } else { $script:failed++; Say "FAIL $name$(if ($null -ne $ms) { " ($ms ms)" })" }
}
function Read-Heard {
    if (-not (Test-Path -LiteralPath $heard)) { return @() }
    $stream = [IO.File]::Open($heard, 'Open', 'Read', 'ReadWrite')
    try { return @(([IO.StreamReader]::new($stream)).ReadToEnd().Split("`n") | Where-Object { $_ }) } finally { $stream.Dispose() }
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

Confirm-Clipboard 'it would be lost, and noted in a temporary file'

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

    # Not `$mark`: that is `$script:mark` here, which Set-Mark changes.
    foreach ($private in @(
            @('ExcludeClipboardContentFromMonitorProcessing', [byte[]](1)),
            @('Clipboard Viewer Ignore', [byte[]](1)),
            @('CanIncludeInClipboardHistory', [byte[]](0, 0, 0, 0)))) {
        Set-Mark
        Copy-As @{ UnicodeText = 'secret'; $private[0] = $private[1] }
        $line = Wait-Line '^news'
        Check "marked $($private[0]): told as private" ($line -eq 'news text private')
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

    Copy-As @{ UnicodeText = 'an ordinary text' }
    Start-Sleep -Milliseconds 700
    $askHistory = (Ask 'write text=never%20kept private' '^wrote') -eq 'wrote -'
    Check 'a private text is written' ($askHistory -and $clip::GetText() -eq 'never kept')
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
        # Some Windows keep none, whatever the setting says (Windows Server 2025); PowerShell 7 cannot ask.
        $keeps = try { [Windows.ApplicationModel.DataTransfer.Clipboard, Windows.ApplicationModel.DataTransfer, ContentType = WindowsRuntime]::IsHistoryEnabled() } catch { $null }
        # That "never kept" is missing says something only of a history that keeps the ordinary text copied before it.
        $kept = $keeps -ne $false -and (Get-Answer 'Press Windows+V: is "an ordinary text" in the list?') -eq 'y'
        if ($keeps) { Check 'an ordinary text is kept in the clipboard history' $kept }
        if ($kept) {
            Check 'what is private is not' ((Get-Answer 'Is "never kept" in the list?') -eq 'n')
        } elseif (-not $keeps) {
            Say 'NOTE this Windows keeps no clipboard history now: whether what is private stays out of it was not checked'
        }
    }
    if (-not $ended) { Say 'STOPPED before its end' }
    Say "DONE passed $script:passed failed $script:failed"
}
if ($script:failed) { exit 1 }
