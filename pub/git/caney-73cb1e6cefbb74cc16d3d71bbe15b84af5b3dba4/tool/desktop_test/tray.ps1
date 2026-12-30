# Checks the icon in the real tray of Windows: the test app as an app that lives there (app/lib/tray_check.dart), its icon found through UI
# Automation and clicked with the real pointer, its menu read and chosen from, its window closed and raised, and Explorer ended and started.
#
# ONLY ON A COMPUTER FOR TESTS, with nobody at it: it takes the pointer and the taskbar for a minute or two. It runs only when it is told the
# computer's own name:
#
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/tray.ps1 -TestComputer NAME -App PATH
#
# Prints a line a check, then `DONE passed P failed F`.
param([Parameter(Mandatory)][string]$TestComputer, [Parameter(Mandatory)][string]$App, [string]$Pictures)
$ErrorActionPreference = 'Stop'
if ($TestComputer -ne $env:COMPUTERNAME) { Write-Output "This is ${env:COMPUTERNAME}: it runs only where -TestComputer names the computer."; exit 2 }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Seen {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string kind, string title);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, IntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [StructLayout(LayoutKind.Sequential)] struct Box { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetMenuStringW(IntPtr menu, uint item, StringBuilder text, int most, uint flags);
    [DllImport("user32.dll")] static extern uint GetMenuState(IntPtr menu, uint item, uint flags);
    [DllImport("user32.dll")] static extern bool GetMenuItemRect(IntPtr window, IntPtr menu, uint item, out Box box);
    public class Line { public string Name; public bool Enabled; public int X, Y; }
    // By their places in the menu (MF_BYPOSITION). An ampersand is written twice.
    public static Line[] Lines(IntPtr window) {
        var menu = SendMessageW(window, 0x1E1, IntPtr.Zero, IntPtr.Zero);
        var lines = new System.Collections.Generic.List<Line>();
        for (uint i = 0; i < GetMenuItemCount(menu); i++) {
            var text = new StringBuilder(200); Box box;
            GetMenuStringW(menu, i, text, 200, 0x400); GetMenuItemRect(IntPtr.Zero, menu, i, out box);
            lines.Add(new Line { Name = text.ToString().Replace("&&", "&"), Enabled = (GetMenuState(menu, i, 0x400) & 3) == 0, X = (box.Left + box.Right) / 2, Y = (box.Top + box.Bottom) / 2 });
        }
        return lines.ToArray();
    }
}
'@
$null = [Seen]::SetProcessDPIAware()
$script:passed = 0; $script:failed = 0
function Check([string]$name, $ok, $more) { if ($ok) { $script:passed++; Write-Output "PASS $name" } else { $script:failed++; Write-Output "FAIL $name   [$more]" } }
function Wait-Until([int]$seconds, [scriptblock]$held) {
    $end = (Get-Date).AddSeconds($seconds)
    while ($true) { $value = & $held; if ($value) { return $value }; if ((Get-Date) -gt $end) { return $value }; Start-Sleep -Milliseconds 100 }
}
$folder = Join-Path $env:TEMP "caney-desktop-tray-$PID"
New-Item -ItemType Directory $folder | Out-Null
$log = Join-Path $folder 'tray.txt'
function Said([string]$want, [int]$times = 1, [int]$seconds = 8) { Wait-Until $seconds { @(Get-Content $log -ErrorAction SilentlyContinue | Where-Object { $_ -match $want }).Count -ge $times } }
function Last { (Get-Content $log -ErrorAction SilentlyContinue | Select-Object -Last 4) -join ' / ' }
function Last-Times { (Get-Content (Join-Path $folder "times-$($process.Id).txt") -ErrorAction SilentlyContinue | Select-Object -Last 4) -join ' / ' }
function Save-Screen([string]$name) {
    if (-not $Pictures) { return }
    $all = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object Drawing.Bitmap $all.Width, $all.Height
    $on = [Drawing.Graphics]::FromImage($picture)
    try { $on.CopyFromScreen(0, 0, 0, 0, $picture.Size); $picture.Save((Join-Path $Pictures "$name.png")) } finally { $on.Dispose(); $picture.Dispose() }
}
$root = [Windows.Automation.AutomationElement]::RootElement
# A taskbar that is just being made may fail the whole question: nothing is found then, and it is asked again.
function Find-All($within, [string]$scope) { try { $within.FindAll($scope, [Windows.Automation.Condition]::TrueCondition) } catch { } }
function Find-Named($within, [string]$want) {
    foreach ($element in Find-All $within 'Descendants') {
        try { if ($element.Current.Name -match $want -and -not $element.Current.BoundingRectangle.IsEmpty) { return $element } } catch { }
    }
}
function Get-Tops([string[]]$kinds) {
    foreach ($top in Find-All $root 'Children') { try { if ($kinds -contains $top.Current.ClassName) { $top } } catch { } }
}
function Click-At($element, [switch]$Right) {
    if ($element -is [Seen+Line]) { $x, $y = $element.X, $element.Y } else { $at = $element.Current.BoundingRectangle; $x, $y = ($at.X + $at.Width / 2), ($at.Y + $at.Height / 2) }
    $null = [Seen]::SetCursorPos([int]$x, [int]$y)
    Start-Sleep -Milliseconds 300
    $down, $up = if ($Right) { 8, 16 } else { 2, 4 }
    [Seen]::mouse_event($down, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 60; [Seen]::mouse_event($up, 0, 0, 0, [IntPtr]::Zero)
}
# The icon, on the taskbar or behind its arrow, which is opened then.
function Find-Icon {
    $bars = @('Shell_TrayWnd'); $flyouts = @('TopLevelWindowForOverflowXamlIsland', 'NotifyIconOverflowWindow')
    foreach ($top in Get-Tops ($bars + $flyouts)) { $icon = Find-Named $top '^caney test, '; if ($icon) { return $icon } }
    foreach ($bar in Get-Tops $bars) { $arrow = Find-Named $bar 'hidden icons'; if ($arrow) { Click-At $arrow; Start-Sleep -Milliseconds 700 } }
    foreach ($top in Get-Tops $flyouts) { $icon = Find-Named $top '^caney test, '; if ($icon) { return $icon } }
}
# .NET's UI Automation gives an open menu with no lines here (a screen reader's older way, MSAA, has them all), so Windows is asked.
function Find-Line([string]$want) {
    $window = [Seen]::FindWindowW('#32768', [NullString]::Value)
    if ($window -eq [IntPtr]::Zero -or -not [Seen]::IsWindowVisible($window)) { return }
    foreach ($line in [Seen]::Lines($window)) { if ($line.Name -match $want) { return $line } }
}
function Main-Window { [Seen]::FindWindowW('FLUTTER_HOST_WINDOW', 'caney tray main') }

$env:CANEY_DESKTOP_MAIN = 'dart'
$env:CANEY_DESKTOP_TRAY = $folder
$process = Start-Process $App -ArgumentList '--background' -PassThru
$null = $process.Handle
try {
    Check 'the tray takes the icon' (Said '^tray shown$' 1 20) (Last)
    Check 'and no window is there' (-not [Seen]::IsWindowVisible((Main-Window)))
    $icon = Wait-Until 10 { Find-Icon }
    Check 'the icon has the tooltip for its name' ($icon -and $icon.Current.Name -match 'caney test, 0') $icon.Current.Name
    Save-Screen 'icon'
    if ($icon) {
        Click-At $icon
        Check 'a click brings the window up, in front' (Said '^icon clicked, in front: true$') (Last)
        Check 'as Windows says too' ([Seen]::GetForegroundWindow() -eq (Main-Window))
        Save-Screen 'raised'
        $null = [Seen]::PostMessageW((Main-Window), 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
        Check 'closing it hides it, and the app goes on' ((Wait-Until 5 { -not [Seen]::IsWindowVisible((Main-Window)) }) -and -not $process.HasExited)
        Click-At (Find-Icon) -Right
        $line = Wait-Until 5 { Find-Line '^Count & go' }
        Check 'the other button opens the menu, its words as written' $line
        Save-Screen 'menu'
        if ($line) { Click-At $line }
        Check 'a line does what it says' (Said '^count 1$') (Last)
        Check 'the icon has its new name' (Wait-Until 5 { (Find-Icon).Current.Name -match 'caney test, 1' })
        Save-Screen 'green'
        # What was behind the arrow closes a moment after the menu, and a click just then meets nothing.
        Start-Sleep -Seconds 1
        Click-At (Find-Icon) -Right
        $line = Wait-Until 5 { Find-Line '^Open \(1\)$' }
        Check 'the menu is of now' $line "$(Get-Date -Format o) / $(Last-Times)"
        [Windows.Forms.SendKeys]::SendWait('{ESC}')
        Check 'Escape closes it' (Wait-Until 5 { -not (Find-Line '^Open') })
        Click-At (Find-Icon) -Right
        $line = Wait-Until 5 { Find-Line '^Open \(1\)$' }
        if ($line) { Click-At $line }
        Check 'Open in the menu brings the window up, in front' (Said '^menu open, in front: true$') (Last)
        $null = [Seen]::PostMessageW((Main-Window), 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
        $null = Wait-Until 5 { -not [Seen]::IsWindowVisible((Main-Window)) }
        $second = Start-Process $App -ArgumentList 'open' -PassThru
        $null = $second.Handle
        Check 'a second start is handed over' ($second.WaitForExit(15000) -and $second.ExitCode -eq 7) $second.ExitCode
        # Windows lets it only where this script itself may take the front.
        Check 'and shows the window of the first' ((Said '^raised by a start, in front: ') -and [Seen]::IsWindowVisible((Main-Window))) (Last)
        $inFront = [Seen]::GetForegroundWindow() -eq (Main-Window)
        Check 'which says rightly whether it is in front' (Said "^raised by a start, in front: $("$inFront".ToLower())$") (Last)
        # Explorer leaves when its taskbar is told to (as by its own hidden menu), and nothing starts it again then.
        $null = [Seen]::PostMessageW((Main-Window), 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
        $null = Wait-Until 5 { -not [Seen]::IsWindowVisible((Main-Window)) }
        $null = [Seen]::PostMessageW([Seen]::FindWindowW('Shell_TrayWnd', [NullString]::Value), 0x5B4, [IntPtr]::Zero, [IntPtr]::Zero)
        $since = [Diagnostics.Stopwatch]::StartNew()
        $gone = Wait-Until 20 { [Seen]::FindWindowW('Shell_TrayWnd', [NullString]::Value) -eq [IntPtr]::Zero }
        $there = Wait-Until 20 { [Seen]::IsWindowVisible((Main-Window)) -and [Seen]::IsIconic((Main-Window)) }
        Check "with no Explorer the hidden window is there, minimised, after $([int]$since.Elapsed.TotalSeconds) s" ($gone -and $there -and (Said '^tray noTray$')) (Last)
        Start-Process explorer
        Check 'Explorer has the icon again, and the window is hidden' ((Wait-Until 60 { -not [Seen]::IsWindowVisible((Main-Window)) }) -and (Said '^tray shown$' 2) -and (Wait-Until 40 { Find-Icon })) (Last)
        # Explorer of this session alone, by its number.
        $session = (Get-Process -Id $PID).SessionId
        foreach ($shell in Get-Process explorer | Where-Object SessionId -eq $session) { Stop-Process -Id $shell.Id -Force }
        $null = Wait-Until 20 { Get-Process explorer -ErrorAction SilentlyContinue | Where-Object SessionId -eq $session }
        if (-not (Get-Process explorer -ErrorAction SilentlyContinue | Where-Object SessionId -eq $session)) { Start-Process explorer }
        Check 'after Explorer started again the icon is there' (Wait-Until 40 { Find-Icon })
        Save-Screen 'again'
        $slower = Start-Process $App -ArgumentList 'slower' -PassThru
        $null = Said '^raised by a start' 2
        Click-At (Find-Icon) -Right
        $line = Wait-Until 8 { Find-Line '^Quit$' }
        if ($line) { Click-At $line }
        Check 'Quit begins the last work' (Said '^last work$') (Last)
        $icon = Find-Icon
        Check 'the icon stays meanwhile' $icon
        if ($icon) {
            Click-At $icon -Right
            $quit = Wait-Until 5 { Find-Line '^Quit$' }
            $open = Find-Line '^Open \(1\)$'
            Check 'its menu has nothing but Quit then' ($quit -and $quit.Enabled -and $open -and -not $open.Enabled)
            Save-Screen 'ending'
            [Windows.Forms.SendKeys]::SendWait('{ESC}')
        }
        Check 'it ends with exit code 0 once that is done' ($process.WaitForExit(15000) -and $process.ExitCode -eq 0 -and (Said '^last work done$')) (Last)
        Check 'the icon is gone at once' (-not (Find-Icon))
    }
} finally {
    if (-not $process.HasExited) { $process.Kill() }
    if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
}
Write-Output "DONE passed $script:passed failed $script:failed"
if ($script:failed -gt 0) { exit 1 }
