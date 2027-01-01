# Drives the test app's open, folder and save dialogs (app/lib/files_check.dart) with each kind of main window, the runner's and one made in
# Dart: one file and several, a folder and where its dialog starts, save, cancel, names outside ASCII, a path over 260 characters, a network path, the window closed
# meanwhile, two windows asking at once, the app ended while a dialog is open, an exit refused, the main window hidden, a window
# destroyed past caney, what stays held after many dialogs, and a dialog that answers nothing (its thread suspended): the window it
# belongs to closed, and the app ended, with windows left and with none, and a dialog that is only slow to close as the app ends.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/files.ps1 -Shown | -Hidden [-Only 'runner'] [-Stuck] [-App PATH]
#
# It drives the dialogs by window messages: no pointer, no key, no clipboard. With -Shown the windows and dialogs are on the
# screen, a few minutes; with -Hidden they are on a desktop that is never shown. The files are made under the temporary folder, and what
# Windows notes of them among the recent files is taken away again. The network path is the administrative share of this computer
# (\\localhost\C$), skipped where the account cannot read it. -Stuck runs the cases of the dialog that answers nothing alone.
param(
    [switch]$Hidden,
    [switch]$Stuck,
    [string]$App,
    [string]$Only = '*',
    [switch]$Shown
)
$ErrorActionPreference = 'Stop'
if (-not $Shown -and -not $Hidden) { 'could not run: it opens windows on this screen. Start it with -Shown where that is wanted, or with -Hidden, which shows nothing.'; exit 2 }
. "$PSScriptRoot\built_app.ps1"
. "$PSScriptRoot\own_desktop.ps1"
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
public sealed class CaneyWindow {
    public long Handle, Owner; public int Id; public bool Enabled; public string Class, ParentClass, Text;
}
public static class CaneyFiles {
    delegate bool Each(IntPtr window, IntPtr data);
    [DllImport("user32.dll", SetLastError = true)] static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(int thread);
    [DllImport("kernel32.dll")] static extern int GetCurrentThreadId();
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop, Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr window, Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr window, int how);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window, int which);
    [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr window);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int most);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int most);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr window, int message, IntPtr w, StringBuilder l, int flags, int ms, out IntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr window, int message, IntPtr w, string l, int flags, int ms, out IntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr window, int message, IntPtr w, IntPtr l, int flags, int ms, out IntPtr result);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, int message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern int GetGuiResources(IntPtr process, int which);
    [DllImport("ntdll.dll")] static extern int NtQueryInformationProcess(IntPtr process, int which, IntPtr into, int size, out int needed);
    [DllImport("ntdll.dll")] static extern int NtQueryObject(IntPtr handle, int which, IntPtr into, int size, out int needed);
    [DllImport("kernel32.dll")] static extern bool DuplicateHandle(IntPtr from, IntPtr handle, IntPtr to, out IntPtr copy, int access, bool inherit, int options);
    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

    /// The process's handles of processes, and all its others.
    public static int[] Handles(IntPtr process) {
        const int room = 1 << 20;
        int needed, processes = 0;
        IntPtr table = Marshal.AllocHGlobal(room), type = Marshal.AllocHGlobal(4096);
        try {
            // ProcessHandleInformation: a count, then entries of 40 bytes with the handle first and its type's number at 28.
            if (NtQueryInformationProcess(process, 51, table, room, out needed) != 0) throw new Win32Exception("no table of handles");
            int many = (int)Marshal.ReadInt64(table);
            Dictionary<int, bool> ofProcess = new Dictionary<int, bool>();
            for (int at = 0; at < many; at++) {
                IntPtr entry = new IntPtr(table.ToInt64() + 16 + at * 40), copy;
                int number = Marshal.ReadInt32(entry, 28);
                bool isProcess;
                if (!ofProcess.TryGetValue(number, out isProcess)) {
                    if (!DuplicateHandle(process, Marshal.ReadIntPtr(entry), GetCurrentProcess(), out copy, 0, false, 2)) continue;
                    // ObjectTypeInformation: the type's name, a UNICODE_STRING.
                    if (NtQueryObject(copy, 2, type, 4096, out needed) == 0)
                        isProcess = ofProcess[number] = Marshal.PtrToStringUni(Marshal.ReadIntPtr(type, 8), Marshal.ReadInt16(type) / 2) == "Process";
                    CloseHandle(copy);
                }
                if (isProcess) processes++;
            }
            return new int[] { processes, many - processes };
        } finally { Marshal.FreeHGlobal(table); Marshal.FreeHGlobal(type); }
    }

    [DllImport("kernel32.dll")] static extern IntPtr OpenThread(int access, bool inherit, int thread);
    [DllImport("kernel32.dll")] static extern int SuspendThread(IntPtr thread);
    [DllImport("kernel32.dll")] static extern int ResumeThread(IntPtr thread);

    public static int ThreadOf(long window) { int process; return GetWindowThreadProcessId((IntPtr)window, out process); }
    /// Stops a thread where it is, or lets it go on.
    public static bool Hold(int thread, bool hold) {
        IntPtr it = OpenThread(2, false, thread); // THREAD_SUSPEND_RESUME
        if (it == IntPtr.Zero) return false;
        try { return (hold ? SuspendThread(it) : ResumeThread(it)) != -1; } finally { CloseHandle(it); }
    }

    /// The desktop the app runs on; zero for the one of the script.
    public static IntPtr Desktop;

    // Messages reach a window only from a thread of its desktop.
    static T On<T>(Func<T> work) {
        if (Desktop == IntPtr.Zero) return work();
        T result = default(T); Exception failed = null;
        Thread thread = new Thread(delegate () {
            try { if (!SetThreadDesktop(Desktop)) throw new Win32Exception(); result = work(); } catch (Exception e) { failed = e; }
        });
        thread.Start(); thread.Join();
        if (failed != null) throw failed;
        return result;
    }
    static string ClassOf(IntPtr window) { StringBuilder name = new StringBuilder(80); GetClassNameW(window, name, 80); return name.ToString(); }
    static CaneyWindow Describe(IntPtr window, bool child) {
        CaneyWindow it = new CaneyWindow();
        it.Handle = window.ToInt64(); it.Owner = GetWindow(window, 4).ToInt64(); it.Id = GetDlgCtrlID(window);
        it.Enabled = IsWindowEnabled(window); it.Class = ClassOf(window);
        StringBuilder text = new StringBuilder(2000);
        if (child) {
            it.ParentClass = ClassOf(GetParent(window));
            IntPtr ignored; SendMessageTimeoutW(window, 0x0D, (IntPtr)2000, text, 2, 2000, out ignored);
        } else GetWindowTextW(window, text, 2000);
        it.Text = text.ToString();
        return it;
    }
    /// The process's visible top-level windows.
    public static CaneyWindow[] Windows(int process) {
        return On(delegate {
            List<CaneyWindow> seen = new List<CaneyWindow>();
            IntPtr desktop = Desktop != IntPtr.Zero ? Desktop : GetThreadDesktop(GetCurrentThreadId());
            EnumDesktopWindows(desktop, delegate (IntPtr window, IntPtr data) {
                int of; GetWindowThreadProcessId(window, out of);
                if (of == process && IsWindowVisible(window)) seen.Add(Describe(window, false));
                return true;
            }, IntPtr.Zero);
            return seen.ToArray();
        });
    }
    public static CaneyWindow[] Children(long window) {
        return On(delegate {
            List<CaneyWindow> seen = new List<CaneyWindow>();
            EnumChildWindows((IntPtr)window, delegate (IntPtr child, IntPtr data) {
                if (IsWindowVisible(child)) seen.Add(Describe(child, true));
                return true;
            }, IntPtr.Zero);
            return seen.ToArray();
        });
    }
    public static bool Minimised(long window) {
        return On(delegate { return IsIconic((IntPtr)window); });
    }
    public static bool Show(long window, int how) {
        return On(delegate { return ShowWindowAsync((IntPtr)window, how); });
    }
    /// EM_GETLIMITTEXT: how much a person may type in an edit box.
    public static long Limit(long window) {
        return On(delegate {
            IntPtr r;
            return SendMessageTimeoutW((IntPtr)window, 0xD5, IntPtr.Zero, IntPtr.Zero, 2, 5000, out r) == IntPtr.Zero ? -1 : r.ToInt64();
        });
    }
    /// WM_SETTEXT, which takes a longer text than the box lets a person type, then EN_CHANGE to the box around it: without that a save
    /// dialog of Windows Server 2025 shows the text and saves under the name it suggested.
    public static bool SetText(long window, string text) {
        return On(delegate {
            IntPtr r, box = (IntPtr)window;
            if (SendMessageTimeoutW(box, 0x0C, IntPtr.Zero, text, 2, 5000, out r) == IntPtr.Zero) return false;
            return SendMessageTimeoutW(GetParent(box), 0x111, (IntPtr)((0x300 << 16) | (GetDlgCtrlID(box) & 0xFFFF)), box, 2, 5000, out r) != IntPtr.Zero;
        });
    }
    public static bool Post(long window, int message, long w) {
        return On(delegate { return PostMessageW((IntPtr)window, message, (IntPtr)w, IntPtr.Zero); });
    }
}
'@

$wmClose = 0x10; $wmCommand = 0x111; $swMinimize = 6; $swRestore = 9; $taskClick = 0x466; $idOk = 1; $idCancel = 2; $idYes = 6; $idNo = 7
$started = Get-Date
$script:passed = 0
$script:failed = 0
$script:process = $null
$script:mark = 0

function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if ($ok) { $script:passed++; Write-Host "PASS $name" } else { $script:failed++; Write-Host "FAIL $name$(if ($detail) { " [$detail]" })" }
}
function Wait-Until([scriptblock]$what, [double]$seconds = 20) {
    $until = (Get-Date).AddSeconds($seconds)
    while ($true) {
        $found = & $what
        if ($found) { return $found }
        if ((Get-Date) -ge $until) { return $null }
        Start-Sleep -Milliseconds 50
    }
}
function Read-Heard {
    $path = Join-Path $script:folder 'heard.txt'
    if (-not (Test-Path -LiteralPath $path)) { return @() }
    try {
        $stream = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite')
        try { return @(([IO.StreamReader]::new($stream, [Text.Encoding]::UTF8)).ReadToEnd().Split("`n") | Where-Object { $_ }) } finally { $stream.Dispose() }
    } catch { return @() }
}
# Gives a command, and marks what was said before it.
function Send-Command([string]$line) {
    $script:mark = @(Read-Heard).Count
    [IO.File]::AppendAllText((Join-Path $script:folder 'commands.txt'), "$line`n")
}
# The first line said since the last command that matches; '' when none came.
function Wait-Line([string]$want, [double]$seconds = 20) {
    $line = Wait-Until { @(Read-Heard | Select-Object -Skip $script:mark | Where-Object { $_ -match $want })[0] } $seconds
    if ($line) { return $line }
    return ''
}
function Get-Windows { if ($script:process.HasExited) { return @() } return @([CaneyFiles]::Windows($script:process.Id)) }
function Get-Window([string]$who) { return @(Get-Windows | Where-Object { $_.Text -eq $script:titles[$who] })[0] }
function Get-Dialogs { return @(Get-Windows | Where-Object { $_.Class -eq '#32770' }) }
# The name box of a file dialog, and its filter box.
# A folder dialog's name box is in no combo box: it has the number 1152.
function Get-NameBox($dialog) { return @([CaneyFiles]::Children($dialog.Handle) | Where-Object { $_.Class -eq 'Edit' -and ($_.ParentClass -eq 'ComboBox' -or $_.Id -eq 1152) })[0] }
function Get-ComboTexts($dialog) { return @([CaneyFiles]::Children($dialog.Handle) | Where-Object { $_.Class -eq 'ComboBox' } | ForEach-Object { $_.Text }) }
# The dialog of the window WHO, once it can be typed in.
function Wait-Dialog([string]$who) {
    $dialog = Wait-Until {
        $owner = Get-Window $who
        if ($owner) {
            $found = @(Get-Dialogs | Where-Object { $_.Owner -eq $owner.Handle })[0]
            if ($found -and (Get-NameBox $found)) { $found }
        }
    } 30
    if ($dialog) { Start-Sleep -Milliseconds 300 }
    return $dialog
}
function Wait-NoDialog([double]$seconds = 10) { return [bool](Wait-Until { @(Get-Dialogs).Count -eq 0 } $seconds) }
function Set-Name($dialog, [string]$text) {
    $box = Get-NameBox $dialog
    [void][CaneyFiles]::SetText($box.Handle, $text)
    return (Get-NameBox $dialog).Text -eq $text
}
function Press($dialog, [int]$button) { [void][CaneyFiles]::Post($dialog.Handle, $wmCommand, $button) }
# TDM_CLICK_BUTTON: the prompts are task dialogs.
function Press-Task($prompt, [int]$button) { [void][CaneyFiles]::Post($prompt.Handle, $taskClick, $button) }
function Choose($dialog, [string]$text) {
    if (-not (Set-Name $dialog $text)) { Write-Host '  the name box did not take the text' }
    Press $dialog $idOk
}
# A folder dialog goes into a path typed at the first press. At the next it chooses the folder its box names, and its box may
# still hold the path: emptied, it chooses the folder shown.
function Choose-Folder($dialog, [string]$text) {
    Choose $dialog $text
    $gone = { @(Get-Dialogs | Where-Object { $_.Handle -eq $dialog.Handle }).Count -eq 0 }
    if (Wait-Until $gone 6) { return }
    if ((Get-NameBox $dialog).Text -ceq $text) { $null = Set-Name $dialog '' }
    Press $dialog $idOk
}
# The prompt a save dialog shows before it writes over a file.
function Wait-Prompt($dialog) { return Wait-Until { @(Get-Dialogs | Where-Object { $_.Owner -eq $dialog.Handle })[0] } 15 }
# Answers or closes what an earlier step left, the prompts first: a dialog with one open takes nothing.
function Clear-Left {
    $left = @(Get-Dialogs).Count
    if (-not $left) { return }
    Write-Host "  left by an earlier step: $left dialogs"
    foreach ($round in 1..5) {
        $dialogs = @(Get-Dialogs)
        $prompts = @($dialogs | Where-Object { @($dialogs.Handle) -contains $_.Owner })
        if ($prompts.Count) {
            foreach ($prompt in $prompts) { Press-Task $prompt $idNo; [void][CaneyFiles]::Post($prompt.Handle, $wmClose, 0) }
        } else { foreach ($dialog in $dialogs) { Press $dialog $idCancel } }
        if (Wait-NoDialog 3) { break }
    }
    # An answer reaches Dart after its dialog has gone: the next command must not take it for its own.
    Start-Sleep -Seconds 1
}
function Get-Paints {
    $text = try { Get-Content -LiteralPath (Join-Path $script:folder 'paints.txt') -Raw -ErrorAction Stop } catch { '' }
    $paints = @{ main = 0; second = 0 }
    foreach ($pair in "$text".Trim().Split(' ')) { $name, $count = $pair.Split('='); if ($count) { $paints[$name] = [int]$count } }
    return $paints
}
function Start-App([string]$main) {
    $script:folder = Join-Path $work "app-$([Guid]::NewGuid().ToString('N').Substring(0, 8))"
    $null = New-Item -ItemType Directory $script:folder
    $script:mark = 0
    $env:CANEY_DESKTOP_FILES = $script:folder
    $env:CANEY_DESKTOP_MAIN = $main
    $script:titles = @{ main = $(if ($main -ne 'runner') { 'caney files main' } else { 'caney_desktop_test' }); second = 'caney files second' }
    $script:process = if ($Hidden) { Get-Process -Id ([CaneyDesktop]::Start($App, $desktopName)) } else { Start-Process -FilePath $App -PassThru }
    $null = $script:process.Handle
    if (-not (Wait-Until { @(Read-Heard) -contains 'ready' } 60)) { throw 'the app did not start' }
}
function Stop-App {
    if ($script:process -and -not $script:process.HasExited) {
        Send-Command 'quit'
        # A busy computer takes many seconds to take a process away, and one that is on its way out cannot be killed.
        if (-not $script:process.WaitForExit(40000)) { $script:process.Kill(); Write-Host '  the app did not end by itself; stopped' }
    }
}
function Open-Second {
    Send-Command 'window'
    $said = Wait-Line '^window '
    return ($said -eq 'window open') -and [bool](Wait-Until { Get-Window 'second' } 15)
}
# What an open dialog answered, as paths, sizes and lengths read.
function Get-Opened([string]$line, [string]$who) {
    if ($line -notlike "$who opened *") { return @() }
    return @($line.Substring("$who opened ".Length).Split('|') | ForEach-Object { $path, $size, $read = $_.Split('?'); @{ path = $path; size = $size; read = $read } })
}
function New-TestFile([string]$path, [string]$text) { [IO.File]::WriteAllText("\\?\$path", $text) }
function Test-Content([string]$path, [string]$text) { return [IO.File]::Exists("\\?\$path") -and [IO.File]::ReadAllText("\\?\$path") -ceq $text }

# The app's tray icon, whose thread is its own. A desktop that is never shown has no taskbar: the app says `noTray` there.
function Add-Tray {
    $asked = [Diagnostics.Stopwatch]::StartNew()
    Send-Command 'tray'
    Write-Host "  the app said: $(Wait-Line '^tray ') after $($asked.ElapsedMilliseconds) ms"
}

# A dialog that answers nothing, as one held by a share that is gone: its thread is stopped. The app's thread waits 3 seconds
# for it at most, and an app that ends does end.
function Test-Stuck([string]$main) {
    foreach ($way in 'by the app', 'as from the taskbar') {
        Start-App $main
        $null = Open-Second
        Send-Command 'open second one'
        $dialog = Wait-Dialog 'second'
        $thread = if ($dialog) { [CaneyFiles]::ThreadOf($dialog.Handle) } else { 0 }
        $stopped = $thread -ne 0 -and [CaneyFiles]::Hold($thread, $true)
        $since = [Diagnostics.Stopwatch]::StartNew()
        if ($way -eq 'by the app') { Send-Command 'shut' } else {
            $script:mark = @(Read-Heard).Count
            [void][CaneyFiles]::Post((Get-Window 'second').Handle, $wmClose, 0)
        }
        $closed = [bool](Wait-Until { -not (Get-Window 'second') } 12)
        [IO.File]::AppendAllText((Join-Path $script:folder 'commands.txt'), "alive held`n")
        $answered = (Wait-Line '^alive held$' 12) -ne ''
        $took = $since.ElapsedMilliseconds
        # A read that meets the app writing the counts gives none, so both are waited for.
        $before = Wait-Until { $seen = Get-Paints; if ($seen.main) { $seen } } 5
        $drawn = $before -and [bool](Wait-Until { (Get-Paints).main -gt $before.main } 5)
        Check "$main`: a dialog that answers nothing, its window closed $way`: the window goes and the app goes on" ($stopped -and $closed -and $answered -and $drawn) "stopped $stopped, gone $closed, answered $answered after $took ms, draws $drawn"
        Write-Host "  answered after $took ms; dialogs on the screen then: $(@(Get-Dialogs).Count)"
        Check "$main`: and another window opens meanwhile" (Open-Second)
        if ($thread) { $null = [CaneyFiles]::Hold($thread, $false) }
        $line = Wait-Line '^second (saved|opened|picked|cancelled|refused|threw)'
        Check "$main`: and once it answers again: cancelled, and nothing stays" ($line -eq 'second cancelled' -and (Wait-NoDialog)) "$line; dialogs left $(@(Get-Dialogs).Count)"
        Stop-App
    }
    # Past caney, as a plug-in might: nothing of the app is ending.
    foreach ($who in 'main', 'second') {
        Start-App $main
        $null = Open-Second
        $third = Get-Window 'second'
        Send-Command "open $who one"
        $dialog = Wait-Dialog $who
        $thread = if ($dialog) { [CaneyFiles]::ThreadOf($dialog.Handle) } else { 0 }
        $stopped = $thread -ne 0 -and [CaneyFiles]::Hold($thread, $true)
        Send-Command "destroy $($third.Handle)"
        $said = Wait-Line '^destroyed ' 20
        Start-Sleep -Seconds 2
        Send-Command 'alive destroyed'
        $goes = (Wait-Line '^alive destroyed$' 12) -ne ''
        Check "$main`: a dialog of the $who window answers nothing, the second window destroyed past caney: the app goes on" ($stopped -and $said -eq 'destroyed True' -and $goes -and -not $script:process.HasExited -and -not (Get-Window 'second')) "stopped $stopped, $said, goes on $goes"
        if ($thread) { $null = [CaneyFiles]::Hold($thread, $false) }
        Clear-Left
        Stop-App
    }
    # One that is only slow is waited for again as the engine ends: the app ends in its own way, with 0 and not its exit code.
    foreach ($end in @(
            @('the app ends itself', { Send-Command 'end' }),
            @('the main window closed', { [void][CaneyFiles]::Post((Get-Window 'main').Handle, $wmClose, 0) }))) {
        $what, $do = $end
        Start-App $main
        $null = Open-Second
        Send-Command 'code 7'
        $null = Wait-Line '^code 7$'
        Send-Command 'open main one'
        $dialog = Wait-Dialog 'main'
        $thread = if ($dialog) { [CaneyFiles]::ThreadOf($dialog.Handle) } else { 0 }
        $stopped = $thread -ne 0 -and [CaneyFiles]::Hold($thread, $true)
        & $do
        # Past the 3 seconds a window that goes waits for its dialog, and short of the 3 the engine's end waits after it.
        Start-Sleep -Milliseconds 3800
        if ($thread) { $null = [CaneyFiles]::Hold($thread, $false) }
        $ended = $script:process.WaitForExit(40000)
        $code = if ($ended) { '0x{0:X8}' -f $script:process.ExitCode } else { 'did not end' }
        Check "$main`: a dialog slow to close, $what`: waited for, and the app ends with 0" ($stopped -and $ended -and $script:process.ExitCode -eq 0) "stopped $stopped, $code"
        if (-not $ended) { $script:process.Kill() }
    }
    $ends = @(
            @('the app ends itself', 'main', { Send-Command 'end' }),
            @('quitApp()', 'main', { Send-Command 'quitapp' }),
            @('the main window closed, its own dialog', 'main', { [void][CaneyFiles]::Post((Get-Window 'main').Handle, $wmClose, 0) }),
            @("the main window closed, the second window's dialog", 'second', { [void][CaneyFiles]::Post((Get-Window 'main').Handle, $wmClose, 0) }),
            @('the app ends itself, with a tray icon asked for', 'main', { Add-Tray; $since.Restart(); Send-Command 'end' }),
            @('quitApp(), with a tray icon asked for', 'main', { Add-Tray; $since.Restart(); Send-Command 'quitapp' }),
            @('exit()', 'main', { Send-Command 'quit' }),
            @("the second window closed, its dialog given up, then the main one", 'second', {
                    [void][CaneyFiles]::Post((Get-Window 'second').Handle, $wmClose, 0)
                    $null = Wait-Until { -not (Get-Window 'second') } 12
                    [void][CaneyFiles]::Post((Get-Window 'main').Handle, $wmClose, 0)
                }))
    # A main window whose closing is the app's own to answer: caney is not told by it that the app ends.
    if ($main -eq 'dart') {
        $ends += , @('the app ends itself, its main window with an onClosed', 'second', { Send-Command 'end' }, 'kept')
        $closeBoth = {
            [void][CaneyFiles]::Post((Get-Window 'second').Handle, $wmClose, 0)
            $null = Wait-Until { -not (Get-Window 'second') } 12
            [void][CaneyFiles]::Post((Get-Window 'main').Handle, $wmClose, 0)
            $null = Wait-Line '^main closed$' 12
        }
        foreach ($how in @(@('quitApp()', 'quitapp'), @('exitApplication', 'end'))) {
            $ends += , @("$($how[0]) with no window left", 'second', ([scriptblock]::Create("& `$closeBoth; `$script:left = @(Get-Windows | ForEach-Object { `$_.Class }) -join ','; Send-Command '$($how[1])'")), 'kept')
        }
    }
    foreach ($end in $ends) {
        $what, $who, $do, $as = $end
        Start-App $(if ($as) { $as } else { $main })
        $null = Open-Second
        Send-Command 'code 7'
        $null = Wait-Line '^code 7$'
        Send-Command "open $who one"
        $dialog = Wait-Dialog $who
        $thread = if ($dialog) { [CaneyFiles]::ThreadOf($dialog.Handle) } else { 0 }
        $stopped = $thread -ne 0 -and [CaneyFiles]::Hold($thread, $true)
        $since = [Diagnostics.Stopwatch]::StartNew()
        $script:left = $null
        & $do
        # One held for good never ends, so the wait is long: a busy computer takes many seconds to take a process away.
        $ended = $script:process.WaitForExit(40000)
        $code = if ($ended) { '0x{0:X8}' -f $script:process.ExitCode } else { 'did not end' }
        # `exit` of dart:io gives its own code.
        $want = if ($what -eq 'exit()') { 0 } else { 7 }
        Check "$main`: a dialog that answers nothing, $what`: the app ends with $want" ($stopped -and $ended -and $script:process.ExitCode -eq $want) "stopped $stopped, $code after $($since.ElapsedMilliseconds) ms"
        Write-Host "  ended after $($since.ElapsedMilliseconds) ms$(if ($null -ne $script:left) { "; on the desktop as it was told to end: $script:left" })"
        if (-not $ended) { $script:process.Kill() }
    }
}

# Every file of the test begins `caney-files-`, so what Windows notes of them among the recent files is found again.
$work = Join-Path ([IO.Path]::GetFullPath($env:TEMP)) "caney-files-$PID"
$null = New-Item -ItemType Directory $work
$first = Join-Path $work 'caney-files-one.txt'
$second = Join-Path $work 'caney-files-two.pdf'
# N with tilde, u with acute, two CJK characters and one outside the basic plane.
$odd = "caney-files-$([char]0xD1)and$([char]0xFA) $([char]0x65E5)$([char]0x672C) $([char]::ConvertFromUtf32(0x1F600))"
$oddFile = Join-Path $work "$odd.txt"
$deep = $work
foreach ($letter in 'a', 'b', 'c', 'd') { $deep = Join-Path $deep "caney-files-$($letter * 60)" }
$null = [IO.Directory]::CreateDirectory("\\?\$deep")
$long = Join-Path $deep "caney-files-$($odd.Substring(12)).txt"
New-TestFile $first 'one'
New-TestFile $second 'second!'
New-TestFile $oddFile 'odd name'
New-TestFile $long 'a long way down'
$oddFolder = Join-Path $work "$odd folder"
$null = [IO.Directory]::CreateDirectory("\\?\$oddFolder")
$share = "\\localhost\$($work.Substring(0, 1))`$$($work.Substring(2))"
$shared = Test-Path -LiteralPath $share
$prepared = @($first, $second, $oddFile, $long) | ForEach-Object { "\\?\$_" }

if ($Hidden) {
    $desktopName = "caney-files-$PID"
    $desktop = [CaneyDesktop]::NewDesktop($desktopName)
    [CaneyFiles]::Desktop = $desktop
}
try {
    foreach ($main in 'runner', 'dart') {
        if ($main -notlike $Only) { continue }
        # What was saved with one kind of main window is taken away before the next: a save of the same name would ask about it.
        foreach ($file in [IO.Directory]::GetFiles("\\?\$work", '*', 'AllDirectories')) {
            if ($file -notin $prepared) { [IO.File]::Delete($file) }
        }
        Write-Host "--- the main window: $(if ($main -eq 'dart') { 'made in Dart' } else { "the runner's" })"
        if ($Stuck) { Test-Stuck $main; continue }
        Start-App $main
        Check "$main`: a second window opens" (Open-Second)

        Clear-Left
        Send-Command 'open main one'
        $dialog = Wait-Dialog 'main'
        Check "$main`: open: a dialog of the main window" ([bool]$dialog)
        if ($dialog) {
            Check "$main`: open: the main window is held back, the other is not" ((-not (Get-Window 'main').Enabled) -and (Get-Window 'second').Enabled)
            $before = Get-Paints
            Send-Command 'alive 1'
            $answered = (Wait-Line '^alive 1$' 5) -ne ''
            Start-Sleep -Milliseconds 700
            $after = Get-Paints
            Check "$main`: open: Dart answers and both windows draw meanwhile" ($answered -and $after.main -gt $before.main -and $after.second -gt $before.second) "$($before.main)/$($before.second) then $($after.main)/$($after.second)"
            Choose $dialog $first
            $line = Wait-Line '^main (opened|cancelled|refused|threw)'
            $got = @(Get-Opened $line 'main')
            Check "$main`: open: the file, its size and its bytes" ($got.Count -eq 1 -and $got[0].path -ceq $first -and $got[0].size -eq '3' -and $got[0].read -eq '3') $line
        }
        Check "$main`: open: no dialog stays and the window is back" ((Wait-NoDialog) -and (Get-Window 'main').Enabled)

        Clear-Left
        Send-Command 'open second many .txt,.pdf'
        $dialog = Wait-Dialog 'second'
        Check "$main`: open several: a dialog of the second window, which alone is held back" ([bool]$dialog -and -not (Get-Window 'second').Enabled -and (Get-Window 'main').Enabled)
        if ($dialog) {
            $filters = @(Get-ComboTexts $dialog)
            Check "$main`: open several: the filter is the extensions asked for" ($filters -contains '*.txt;*.pdf') ($filters -join ' / ')
            Choose $dialog "`"$first`" `"$second`""
            $line = Wait-Line '^second (opened|cancelled|refused|threw)'
            $got = @(Get-Opened $line 'second')
            Check "$main`: open several: both files" ($got.Count -eq 2 -and (@($got.path) -ccontains $first) -and (@($got.path) -ccontains $second)) $line
        }
        $null = Wait-NoDialog

        foreach ($case in @(@('a name outside ASCII', $oddFile, '8'), @("a path of $($long.Length) characters", $long, '15'))) {
            Clear-Left
            $what, $path, $size = $case
            Send-Command 'open main one'
            $dialog = Wait-Dialog 'main'
            if ($dialog) { Choose $dialog $path }
            $line = Wait-Line '^main (opened|cancelled|refused|threw)'
            $got = @(Get-Opened $line 'main')
            Check "$main`: open: $what comes whole" ($got.Count -eq 1 -and $got[0].path -ceq $path -and $got[0].size -eq $size -and $got[0].read -eq $size) $line
        }
        if ($shared) {
            Clear-Left
            $path = Join-Path $share 'caney-files-one.txt'
            Send-Command 'open main one'
            $dialog = Wait-Dialog 'main'
            if ($dialog) { Choose $dialog $path }
            $line = Wait-Line '^main (opened|cancelled|refused|threw)' 40
            $got = @(Get-Opened $line 'main')
            Check "$main`: open: a file on a network share comes by its network path" ($got.Count -eq 1 -and $got[0].path -ieq $path -and $got[0].read -eq '3') $line
        } else { Write-Host "SKIP $main`: open: the share $share cannot be read" }

        foreach ($way in @(@('its Cancel button', { param($d) Press $d $idCancel }), @('its close button', { param($d) [void][CaneyFiles]::Post($d.Handle, $wmClose, 0) }))) {
            Clear-Left
            Send-Command 'open main many'
            $dialog = Wait-Dialog 'main'
            if ($dialog) { & $way[1] $dialog }
            $line = Wait-Line '^main (opened|cancelled|refused|threw)'
            Check "$main`: open: closed by $($way[0]) is cancelled" ($line -eq 'main cancelled' -and (Wait-NoDialog)) $line
        }

        Clear-Left
        $suggested = 'caney-files-suggested.txt'
        Send-Command "save main $suggested"
        $dialog = Wait-Dialog 'main'
        Check "$main`: save: a dialog of the main window" ([bool]$dialog)
        if ($dialog) {
            $name = (Get-NameBox $dialog).Text
            # Windows shows the extension or not as the person has it in Explorer.
            Check "$main`: save: the suggested name" ($name -ceq $suggested -or $name -ceq 'caney-files-suggested') $name
            $target = Join-Path $work "$odd saved"
            Choose $dialog $target
            $line = Wait-Line '^main (saved|cancelled|refused|threw)'
            Check "$main`: save: the extension is added to a name typed without one" ($line -ceq "main saved $target.txt") $line
            Check "$main`: save: the bytes are there" (Test-Content "$target.txt" "saved by main`n")
        }
        $null = Wait-NoDialog
        # Windows reads %NAME% in the name box as a variable and takes some characters for no name: what is suggested has none, and
        # is no longer than a file name can be. Typed back with its folder, it is saved as the box showed it.
        foreach ($case in @(
                @('with % and other characters of Windows', 'caney-files-100%OS%<a>.txt', '^caney-files-100_OS__a_(\.txt)?$'),
                @('of 316 characters', "caney-files-$('x' * 300).txt", '^caney-files-x{239}(\.txt)?$'))) {
            $what, $given, $pattern = $case
            Clear-Left
            Send-Command "save main $([Uri]::EscapeDataString($given))"
            $dialog = Wait-Dialog 'main'
            $name = ''
            $limit = ''
            if ($dialog) {
                $name = (Get-NameBox $dialog).Text
                $limit = [CaneyFiles]::Limit((Get-NameBox $dialog).Handle)
                Choose $dialog (Join-Path $work $name)
            }
            $line = Wait-Line '^main (saved|cancelled|refused|threw)'
            $saved = Join-Path $work "$($name -replace '\.txt$').txt"
            Check "$main`: save: a suggested name $what" ($name -cmatch $pattern -and $line -ceq "main saved $saved" -and (Test-Content $saved "saved by main`n")) "$name; $line"
            Write-Host "  the box holds $($name.Length) characters and lets $limit be typed"
        }
        Clear-Left
        $target = Join-Path $deep 'caney-files-long save.txt'
        Send-Command "save second $suggested"
        $dialog = Wait-Dialog 'second'
        if ($dialog) { Choose $dialog $target }
        $line = Wait-Line '^second (saved|cancelled|refused|threw)'
        Check "$main`: save: a path of $($target.Length) characters" ($line -ceq "second saved $target" -and (Test-Content $target "saved by second`n")) $line
        if ($shared) {
            Clear-Left
            $target = Join-Path $share 'caney-files-shared save.txt'
            Send-Command "save main $suggested"
            $dialog = Wait-Dialog 'main'
            if ($dialog) { Choose $dialog $target }
            $line = Wait-Line '^main (saved|cancelled|refused|threw)' 40
            Check "$main`: save: to a network share" ($line -ieq "main saved $target" -and (Test-Content (Join-Path $work 'caney-files-shared save.txt') "saved by main`n")) $line
        }

        Clear-Left
        Send-Command "save main $suggested"
        $dialog = Wait-Dialog 'main'
        if ($dialog) { Press $dialog $idCancel }
        $line = Wait-Line '^main (saved|cancelled|refused|threw)'
        Check "$main`: save: cancelled" ($line -eq 'main cancelled' -and (Wait-NoDialog)) $line

        Clear-Left
        # A folder. Its button pressed with nothing typed answers the folder the dialog shows.
        Send-Command "folder main $([Uri]::EscapeDataString($work))"
        $dialog = Wait-Dialog 'main'
        Check "$main`: folder: a dialog of the main window, which alone is held back" ([bool]$dialog -and -not (Get-Window 'main').Enabled -and (Get-Window 'second').Enabled)
        if ($dialog) { Press $dialog $idOk }
        $line = Wait-Line '^main (picked|cancelled|refused|threw)'
        Check "$main`: folder: it opens at the folder asked for" ($line -ceq "main picked $work") $line
        foreach ($case in @(
                @('a start written with forward slashes', $oddFolder.Replace('\', '/'), $oddFolder),
                @("a start of $($deep.Length) characters", $deep, $deep))) {
            Clear-Left
            $what, $from, $path = $case
            Send-Command "folder second $([Uri]::EscapeDataString($from))"
            $dialog = Wait-Dialog 'second'
            if ($dialog) { Press $dialog $idOk }
            $line = Wait-Line '^second (picked|cancelled|refused|threw)'
            Check "$main`: folder: $what" ($line -ceq "second picked $path") $line
        }
        $typed = @(@('a folder typed, its name outside ASCII', $oddFolder), @("a folder typed, of $($deep.Length) characters", $deep))
        if ($shared) { $typed += , @('a folder of a network share', $share) }
        foreach ($case in $typed) {
            Clear-Left
            $what, $path = $case
            Send-Command 'folder main'
            $dialog = Wait-Dialog 'main'
            if ($dialog) { Choose-Folder $dialog $path }
            $line = Wait-Line '^main (picked|cancelled|refused|threw)' 40
            Check "$main`: folder: $what" ($line -ieq "main picked $path") $line
        }
        Clear-Left
        Send-Command "folder main $([Uri]::EscapeDataString((Join-Path $work 'caney-files-not there')))"
        $dialog = Wait-Dialog 'main'
        Check "$main`: folder: a start that is not there is no error" ([bool]$dialog)
        if ($dialog) { Press $dialog $idCancel }
        $line = Wait-Line '^main (picked|cancelled|refused|threw)'
        Check "$main`: folder: cancelled" ($line -eq 'main cancelled' -and (Wait-NoDialog)) $line

        Clear-Left
        $kept = Join-Path $work 'caney-files-kept.txt'
        New-TestFile $kept 'old'
        Send-Command "save main $suggested"
        $dialog = Wait-Dialog 'main'
        if ($dialog) {
            Choose $dialog $kept
            $prompt = Wait-Prompt $dialog
            Check "$main`: save: it asks before it writes over a file" ([bool]$prompt)
            if ($prompt) {
                Press-Task $prompt $idNo
                $stayed = [bool](Wait-Until { @(Get-Dialogs).Count -eq 1 } 10)
                Check "$main`: save: no keeps the file and the dialog" ($stayed -and (Test-Content $kept 'old') -and (Wait-Line '^main (saved|cancelled)' 1) -eq '')
                Press $dialog $idOk
                $prompt = Wait-Prompt $dialog
                if ($prompt) { Press-Task $prompt $idYes }
                $line = Wait-Line '^main (saved|cancelled|refused|threw)'
                Check "$main`: save: yes writes over it" ($line -ceq "main saved $kept" -and (Test-Content $kept "saved by main`n")) $line
            }
        }

        Clear-Left
        Send-Command 'open main one'
        $ofMain = Wait-Dialog 'main'
        Send-Command 'open main one'
        $line = Wait-Line '^main (refused|opened|cancelled|threw)' 5
        Check "$main`: a second dialog for a window that has one is refused" ($line -eq 'main refused' -and @(Get-Dialogs).Count -eq 1) $line
        Send-Command 'folder main'
        $line = Wait-Line '^main (refused|picked|cancelled|threw)' 5
        Check "$main`: and so is a folder dialog for it" ($line -eq 'main refused' -and @(Get-Dialogs).Count -eq 1) $line
        Send-Command "save second $suggested"
        $ofSecond = Wait-Dialog 'second'
        Check "$main`: two windows at once have a dialog each" ([bool]$ofMain -and [bool]$ofSecond -and @(Get-Dialogs).Count -eq 2 -and -not (Get-Window 'main').Enabled -and -not (Get-Window 'second').Enabled)
        if ($ofMain -and $ofSecond) {
            $before = Get-Paints
            Start-Sleep -Milliseconds 700
            $after = Get-Paints
            Check "$main`: both windows draw with both dialogs open" ($after.main -gt $before.main -and $after.second -gt $before.second)
            # The first one asked is answered last.
            Choose $ofSecond (Join-Path $work 'caney-files-at once.txt')
            $line = Wait-Line '^(main|second) (saved|opened|cancelled|refused|threw)'
            Check "$main`: the second one answers while the first stays open" ($line -like 'second saved *' -and @(Get-Dialogs).Count -eq 1) $line
            $script:mark = @(Read-Heard).Count
            Choose $ofMain $first
            $line = Wait-Line '^main (opened|cancelled|refused|threw)'
            Check "$main`: and the first answers its own" (@(Get-Opened $line 'main')[0].path -ceq $first) $line
        }

        foreach ($way in 'by the app', 'as from the taskbar') {
            foreach ($kind in 'open second one', "save second $suggested", 'folder second') {
                Clear-Left
                $verb = $kind.Split(' ')[0]
                if (-not (Get-Window 'second')) { $null = Open-Second }
                Send-Command $kind
                $dialog = Wait-Dialog 'second'
                if ($way -eq 'by the app') { Send-Command 'shut' } else {
                    $script:mark = @(Read-Heard).Count
                    [void][CaneyFiles]::Post((Get-Window 'second').Handle, $wmClose, 0)
                }
                $line = Wait-Line '^second (saved|opened|picked|cancelled|refused|threw)'
                $gone = Wait-NoDialog
                Check "$main`: the window with its $verb dialog, closed $way`: cancelled, and nothing stays" ([bool]$dialog -and $line -eq 'second cancelled' -and $gone -and -not (Get-Window 'second')) "$line; dialogs left $(@(Get-Dialogs).Count)"
            }
        }
        Clear-Left
        # With the prompt to write over a file open.
        $kept = Join-Path $work 'caney-files-prompt.txt'
        New-TestFile $kept 'old'
        $null = Open-Second
        Send-Command "save second $suggested"
        $dialog = Wait-Dialog 'second'
        $prompt = $null
        if ($dialog) { Choose $dialog $kept; $prompt = Wait-Prompt $dialog }
        $script:mark = @(Read-Heard).Count
        [void][CaneyFiles]::Post((Get-Window 'second').Handle, $wmClose, 0)
        $line = Wait-Line '^second (saved|opened|cancelled|refused|threw)'
        $gone = Wait-NoDialog
        Check "$main`: the window closed with the prompt open: cancelled, the file kept" ([bool]$prompt -and $line -eq 'second cancelled' -and $gone -and (Test-Content $kept 'old')) "$line; dialogs left $(@(Get-Dialogs).Count)"

        Clear-Left
        # Past caney, as a plug-in might.
        $null = Open-Second
        $other = Get-Window 'second'
        Send-Command 'open second one'
        $ofSecond = Wait-Dialog 'second'
        Send-Command 'open main one'
        $ofMain = Wait-Dialog 'main'
        Send-Command "destroy $($other.Handle)"
        $line = Wait-Line '^second (saved|opened|cancelled|refused|threw)'
        Start-Sleep -Seconds 1
        Check "$main`: the second window destroyed past caney: its dialog is cancelled, the main window's stays" ([bool]$ofSecond -and [bool]$ofMain -and $line -eq 'second cancelled' -and @(Get-Dialogs).Count -eq 1 -and -not $script:process.HasExited) "$line; dialogs $(@(Get-Dialogs).Count)"
        Send-Command 'alive destroyed'
        Check "$main`: and the app goes on" ((Wait-Line '^alive destroyed$' 5) -ne '')
        foreach ($left in @(Get-Dialogs)) { Press $left $idCancel }
        # Its dialog is off the screen before the answer is in Dart, and the window has one until it is.
        $null = Wait-Line '^main (opened|cancelled|refused|threw)'
        $null = Wait-NoDialog

        Clear-Left
        # Minimising is not hiding: Windows takes the dialog off the screen with its window and brings it back.
        Send-Command 'open main one'
        $ofMain = Wait-Dialog 'main'
        $window = Get-Window 'main'
        if ($ofMain -and $window) {
            # As "Show desktop" or the app does it: the window its dialog holds back takes no minimise command.
            [void][CaneyFiles]::Show($window.Handle, $swMinimize)
            $away = (Wait-Until { [CaneyFiles]::Minimised($window.Handle) }) -and (Wait-NoDialog)
            $asked = Wait-Line '^main (opened|cancelled|refused|threw)' 1
            [void][CaneyFiles]::Show($window.Handle, $swRestore)
            $back = [bool](Wait-Until { @(Get-Dialogs | Where-Object { $_.Handle -eq $ofMain.Handle }).Count -eq 1 } 10)
            Check "$main`: minimised with its dialog open: the dialog goes with it, unanswered, and comes back" ($away -and $asked -eq '' -and $back) "away $away, $asked, back $back"
            Press $ofMain $idCancel
            $null = Wait-Line '^main (opened|cancelled|refused|threw)'
        } else { Check "$main`: minimised with its dialog open: the dialog goes with it, unanswered, and comes back" $false "no dialog; $(@(Read-Heard | Select-Object -Skip $script:mark) -join ', ')" }
        $null = Wait-NoDialog

        if ($main -eq 'dart') {
            Clear-Left
            $null = Open-Second
            Send-Command 'open second one'
            $ofSecond = Wait-Dialog 'second'
            Send-Command 'open main one'
            $ofMain = Wait-Dialog 'main'
            $window = Get-Window 'main'
            Send-Command 'hide'
            $line = Wait-Line '^main (saved|opened|cancelled|refused|threw)'
            Start-Sleep -Seconds 1
            $minimised = [CaneyFiles]::Minimised($window.Handle)
            Check "$main`: the main window hidden with its dialog open: cancelled, the other window's stays" ([bool]$ofMain -and [bool]$ofSecond -and $line -eq 'main cancelled' -and @(Get-Dialogs).Count -eq 1) "$line; dialogs $(@(Get-Dialogs).Count); minimised $minimised"
            Send-Command 'open main one'
            $line = Wait-Line '^main (saved|opened|cancelled|refused|threw)' 10
            Check "$main`: and it asks for none while it is hidden" ($line -eq 'main refused' -and @(Get-Dialogs).Count -eq 1) $line
            Send-Command 'show'
            $null = Wait-Line '^shown$'
            $null = Wait-Until { -not [CaneyFiles]::Minimised($window.Handle) }
            Send-Command 'open main one'
            $ofMain = Wait-Dialog 'main'
            Check "$main`: and shown again it does" ([bool]$ofMain)
        }

        Clear-Left
        # What is held: the first dialogs load the shell, so the count starts after them.
        $cycle = {
            param([int]$times)
            foreach ($at in 1..$times) {
                Send-Command @('open main many .txt', "save main $suggested", 'folder main')[$at % 3]
                $dialog = Wait-Dialog 'main'
                if ($dialog) { Press $dialog $idCancel }
                $null = Wait-Line '^main (cancelled|refused|threw)'
                $null = Wait-NoDialog
            }
        }
        $held = {
            Start-Sleep -Seconds 3
            $script:process.Refresh()
            $processes, $others = [CaneyFiles]::Handles($script:process.Handle)
            @{ processes = $processes; others = $others; threads = $script:process.Threads.Count
               gdi = [CaneyFiles]::GetGuiResources($script:process.Handle, 0); user = [CaneyFiles]::GetGuiResources($script:process.Handle, 1) }
        }
        & $cycle 6
        $before = & $held
        & $cycle 20
        $after = & $held
        $said = "handles $($before.others) to $($after.others), threads $($before.threads) to $($after.threads), GDI $($before.gdi) to $($after.gdi), USER $($before.user) to $($after.user)"
        Write-Host "  held after 6 dialogs and after 26: $said"
        # Apart: Windows' dialog keeps handles to its own process each time it is shown, in a program of any kind.
        Write-Host "  handles of processes, the dialog's own: $($before.processes) to $($after.processes)"
        # A dialog that left one thing behind each time would show 20.
        Check "$main`: 20 dialogs more hold no more" ($after.others - $before.others -lt 20 -and $after.threads - $before.threads -lt 10 -and $after.gdi - $before.gdi -lt 20 -and $after.user - $before.user -lt 20) $said
        Stop-App

        foreach ($end in @(
                @('the app ends itself with a dialog of its main window open', 'main', { Send-Command 'end' }),
                @('the app ends itself with a folder dialog open', 'main', { Send-Command 'end' }, 'folder main'),
                @("the main window closed with the second window's dialog open", 'second', { [void][CaneyFiles]::Post((Get-Window 'main').Handle, $wmClose, 0) }),
                @('the main window told to close with its own dialog open', 'main', { [void][CaneyFiles]::Post((Get-Window 'main').Handle, $wmClose, 0) }),
                @('exit() with a dialog open', 'main', { Send-Command 'quit' }))) {
            $what, $who, $do, $ask = $end
            Start-App $main
            $null = Open-Second
            Send-Command $(if ($ask) { $ask } else { "open $who one" })
            $dialog = Wait-Dialog $who
            & $do
            $ended = $script:process.WaitForExit(20000)
            $code = if ($ended) { '0x{0:X8}' -f $script:process.ExitCode } else { 'did not end' }
            Check "$main`: $what`: the app ends with 0" ([bool]$dialog -and $ended -and $script:process.ExitCode -eq 0) $code
            if (-not $ended) { $script:process.Kill() }
        }

        # An exit that may be refused: the dialog stays in an app that goes on.
        Start-App $main
        $null = Open-Second
        Send-Command 'refuse'
        $null = Wait-Line '^refusing$'
        Send-Command 'open main one'
        $dialog = Wait-Dialog 'main'
        Send-Command 'ask'
        $line = Wait-Line '^asked '
        $answer = Wait-Line '^main (opened|cancelled|refused|threw)' 2
        Check "$main`: an exit asked for and refused leaves the dialog open" ([bool]$dialog -and $line -eq 'asked cancel' -and $answer -eq '' -and @(Get-Dialogs).Count -eq 1) "$line; $answer; dialogs $(@(Get-Dialogs).Count)"
        Send-Command 'allow'
        $null = Wait-Line '^allowing$'
        Send-Command 'ask'
        $ended = $script:process.WaitForExit(20000)
        $code = if ($ended) { '0x{0:X8}' -f $script:process.ExitCode } else { 'did not end' }
        Check "$main`: and one nobody refuses ends the app with 0" ($ended -and $script:process.ExitCode -eq 0) $code
        if (-not $ended) { $script:process.Kill() }
        Test-Stuck $main
    }
    # `closing: MainClosing.hides`: the close of the taskbar reaches a window that a dialog holds back.
    if ('dart' -like $Only -and -not $Stuck) {
        Write-Host '--- the main window: made in Dart, its closing hides it'
        Start-App 'hides'
        Send-Command 'open main one'
        $ofMain = Wait-Dialog 'main'
        $window = Get-Window 'main'
        $script:mark = @(Read-Heard).Count
        [void][CaneyFiles]::Post($window.Handle, $wmClose, 0)
        $line = Wait-Line '^main (saved|opened|cancelled|refused|threw)'
        $gone = Wait-NoDialog
        $minimised = [CaneyFiles]::Minimised($window.Handle)
        Check 'hides: closed with its dialog open: cancelled, no dialog stays, the window is away and the app goes on' ([bool]$ofMain -and $line -eq 'main cancelled' -and $gone -and $minimised -and -not $script:process.HasExited) "$line; dialogs left $(@(Get-Dialogs).Count); minimised $minimised"
        Send-Command 'quitapp'
        $ended = $script:process.WaitForExit(20000)
        Check 'hides: and quitApp() ends it with 0' ($ended -and $script:process.ExitCode -eq 0)
        if (-not $ended) { $script:process.Kill() }
    }
} finally {
    if ($script:process -and -not $script:process.HasExited) { $script:process.Kill() }
    Remove-Item Env:CANEY_DESKTOP_FILES, Env:CANEY_DESKTOP_MAIN -ErrorAction Ignore
    if ($Hidden) { $null = [CaneyDesktop]::CloseDesktop($desktop) }
    Start-Sleep -Milliseconds 500
    try { [IO.Directory]::Delete("\\?\$work", $true) } catch { Write-Host "left behind: $work ($($_.Exception.Message))" }
    Get-ChildItem -LiteralPath "$env:APPDATA\Microsoft\Windows\Recent" -Filter 'caney-files-*.lnk' -ErrorAction Ignore |
        Where-Object { $_.LastWriteTime -ge $started } | ForEach-Object { Remove-Item -LiteralPath $_.FullName }
}
"DONE passed $script:passed failed $script:failed"
if ($script:failed -or -not $script:passed) { exit 1 }
