# For the scripts beside it: `. "$PSScriptRoot\own_desktop.ps1"` gives [CaneyDesktop], which starts a program on a desktop that is never shown:
# nothing of it is on the screen, and it can have no keyboard. The clipboard is the same as the screen's.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
public static class CaneyDesktop {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Startup {
        public int size; public string reserved, desktop, title;
        public int x, y, width, height, columns, rows, fill, flags;
        public short show, more; public IntPtr moreBytes, input, output, error;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Started { public IntPtr process, thread; public int processId, threadId; }
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateProcessW(string app, StringBuilder line, IntPtr process, IntPtr thread, bool inherit, int flags, IntPtr environment, string folder, ref Startup startup, out Started started);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateDesktopW(string name, IntPtr device, IntPtr mode, int flags, uint access, IntPtr security);
    [DllImport("user32.dll")] public static extern bool CloseDesktop(IntPtr desktop);

    /// A desktop beside the one on the screen, which nothing here ever switches to.
    public static IntPtr NewDesktop(string name) {
        // GENERIC_ALL.
        IntPtr desktop = CreateDesktopW(name, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
        if (desktop == IntPtr.Zero) throw new Win32Exception();
        return desktop;
    }
    /// Starts app with this process's environment, on the desktop of that name; null for the one of this script.
    public static int Start(string app, string desktop) { return Start(app, null, desktop, null); }
    /// The same with a command line, whole, and the folder it is started in.
    public static int Start(string app, string line, string desktop, string folder) {
        Startup startup = new Startup();
        startup.size = Marshal.SizeOf(typeof(Startup));
        startup.desktop = desktop;
        Started started;
        if (!CreateProcessW(app, line == null ? null : new StringBuilder(line), IntPtr.Zero, IntPtr.Zero, false, 0, IntPtr.Zero, folder, ref startup, out started)) throw new Win32Exception();
        CloseHandle(started.process);
        CloseHandle(started.thread);
        return started.processId;
    }
    delegate bool Each(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(int thread);
    [DllImport("kernel32.dll")] static extern int GetCurrentThreadId();
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop, Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int most);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int most);
    // The process's windows on [desktop] (zero: the one of this script), "class: title" each.
    public static string[] Windows(IntPtr desktop, int process, bool visibleOnly) {
        List<string> seen = new List<string>();
        if (desktop == IntPtr.Zero) desktop = GetThreadDesktop(GetCurrentThreadId());
        EnumDesktopWindows(desktop, delegate (IntPtr window, IntPtr data) {
            int of; GetWindowThreadProcessId(window, out of);
            if (of == process && (!visibleOnly || IsWindowVisible(window))) {
                StringBuilder kind = new StringBuilder(80), title = new StringBuilder(80);
                GetClassNameW(window, kind, 80); GetWindowTextW(window, title, 80);
                seen.Add(kind + ": " + title);
            }
            return true;
        }, IntPtr.Zero);
        return seen.ToArray();
    }
    public static int InUse() { int p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
}
'@

# Runs $Exe there until it ends, $Seconds at most. $Watch is called with the windows it shows on its own desktop ("class: title"), over and over.
# Answers its exit code (null when it had to be stopped), and what of it was seen on the shown desktop.
function Invoke-Hidden([string]$Exe, [string]$Arguments = '', [int]$Seconds = 60, [scriptblock]$Watch = {}) {
    $name = "caney-hidden-$PID"
    $desktop = [CaneyDesktop]::NewDesktop($name)
    $seen = 0; $keys = 0
    try {
        $id = [CaneyDesktop]::Start($Exe, "`"$Exe`" $Arguments", $name, $PSScriptRoot)
        $process = Get-Process -Id $id
        $null = $process.Handle
        $end = (Get-Date).AddSeconds($Seconds)
        while ((Get-Date) -lt $end -and -not $process.HasExited) {
            $seen = [Math]::Max($seen, [CaneyDesktop]::Windows([IntPtr]::Zero, $id, $false).Count)
            if ([CaneyDesktop]::InUse() -eq $id) { $keys++ }
            & $Watch @([CaneyDesktop]::Windows($desktop, $id, $true))
            Start-Sleep -Milliseconds 10
        }
        $code = if ($process.HasExited) { $process.ExitCode } else { $process.Kill(); $null }
    } finally { $null = [CaneyDesktop]::CloseDesktop($desktop) }
    [pscustomobject]@{ ExitCode = $code; OnScreen = $seen; HadKeyboard = $keys }
}
