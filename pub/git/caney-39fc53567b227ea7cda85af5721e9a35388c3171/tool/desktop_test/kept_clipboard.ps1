# For a script that needs the clipboard of the person who starts it: `. "$PSScriptRoot\kept_clipboard.ps1"`, then `Confirm-Clipboard` before
# anything is touched, which ends the script on "n" or with private contents there, and `Restore-Clipboard` first in the `finally`.
# The script refuses to start with its output in a pipe or a file: PowerShell kills it there at Ctrl+C, before it could put anything back.
# Nothing here prints what is on the clipboard, only its formats.

Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace Caney -Name User -MemberDefinition @'
[DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
[DllImport("user32.dll")] public static extern IntPtr GetOpenClipboardWindow();
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
'@
$clip = [System.Windows.Forms.Clipboard]

# To the console and not by PowerShell's own ways: after Ctrl+C the first word said by those ends a `finally`, before anything is put back.
function Say([string]$line) {
    try { [Console]::WriteLine($line) } catch { }
}
function Get-Answer([string]$question) {
    Say "$question (y or n, then Enter)"
    return "$([Console]::In.ReadLine())".Trim()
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

# Looks at what is there, says what of it cannot be put back, and asks.
function Confirm-Clipboard([string]$ifCopied = 'it would be lost') {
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
        Say "Copy nothing until this is done: $ifCopied."
        Say 'Do not close this window before it is done; Ctrl+C ends it and puts your clipboard back.'
        if ((Get-Answer 'Go on?') -ne 'y') { exit 2 }
        if ((Get-Number) -eq $number) { break }
        Say 'Something was copied meanwhile. Looking again.'
    }
}
