# Minimises the test app, as one that lives in the tray with `minimizeHides` (app/lib/tray_check.dart), in each way a person can, with real
# keys and the pointer, and says what became of its window, which is read from outside the app. With nothing to do for anybody.
#
# ONLY ON A COMPUTER FOR TESTS, with nobody at it: it takes the keyboard and the pointer for some minutes, minimises every window,
# and changes the screen's resolution. It runs only when it is told the computer's own name; -Lock locks the session as its last case and
# leaves it so. The windows it minimised, the settings it changed and the resolution are put back, also when it fails half way (not when
# its process is ended).
#
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/minimize.ps1 -TestComputer NAME -App PATH [-Lock]
#
# Prints a line a case: `ok  CASE [WHAT THE APP WROTE] -> STATE` where the window did what caney means it to,
# `NOT CASE [...] -> STATE (meant: STATE)` where it did not, `--- CASE -> not run: WHY`; then `DONE ok N not M not-run K`. STATE is what
# Windows says of the window: `hidden`, `minimised`, `maximised` or `on the screen`. A case is judged only once the app has written that the
# click or the key reached its window; else it is not run, whatever the state. A key is sent only while the window it is meant for is the one
# in front. Ends with exit code 1 on any NOT or case not run (so without -Lock too), 2 where it refuses to run, else 0.
# Not tried: a second display unplugged while the window is hidden.
param([Parameter(Mandatory)][string]$TestComputer, [Parameter(Mandatory)][string]$App, [switch]$Lock)
$ErrorActionPreference = 'Stop'
if ($TestComputer -ne $env:COMPUTERNAME) { Write-Output "This is ${env:COMPUTERNAME}: it runs only where -TestComputer names the computer."; exit 2 }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Seen {
    [StructLayout(LayoutKind.Sequential)] public struct Box { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Spot { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] struct TitleBar {
        public int Size; public Box Bar;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 6)] public int[] States;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 6)] public Box[] Parts;
    }
    [DllImport("user32.dll", EntryPoint = "SendMessageW")] static extern IntPtr AskTitleBar(IntPtr window, uint message, IntPtr w, ref TitleBar bar);
    // WM_GETTITLEBARINFOEX: part 2 is the minimise button, in the screen's pixels.
    public static Box MinimizeButton(IntPtr window) {
        var bar = new TitleBar(); bar.Size = Marshal.SizeOf(typeof(TitleBar));
        AskTitleBar(window, 0x33F, IntPtr.Zero, ref bar);
        return bar.Parts[2];
    }
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Spot spot);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window, uint which);
    // The window, not a child of one, that a click there would meet.
    public static IntPtr At(int x, int y) { var spot = new Spot(); spot.X = x; spot.Y = y; return GetAncestor(WindowFromPoint(spot), 2); }
    delegate bool Each(IntPtr window, IntPtr more);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr more);
    // The windows that are on the screen and not minimised, the one over the others first.
    public static IntPtr[] Standing() {
        var found = new System.Collections.Generic.List<IntPtr>();
        EnumWindows((window, more) => { if (IsWindowVisible(window) && !IsIconic(window)) found.Add(window); return true; }, IntPtr.Zero);
        return found.ToArray();
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string kind, string title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string kind, string title);
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr window, int what, out int value, int size);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int how);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr window, int how);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Box box);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int which);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, IntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
    [DllImport("user32.dll")] public static extern bool LockWorkStation();
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
$null = [Seen]::SetProcessDPIAware()
$script:ok = 0; $script:not = 0; $script:notRun = 0
function Say([string]$case, [string]$meant, [string]$got) {
    if ($got -eq $meant) { $script:ok++; Write-Output "ok  $case -> $got" } else { $script:not++; Write-Output "NOT $case -> $got (meant: $meant)" }
}
function Skip-Case([string]$case, [string]$why) { $script:notRun++; Write-Output "--- $case -> not run: $why" }
function Wait-Until([int]$seconds, [scriptblock]$held) {
    $end = (Get-Date).AddSeconds($seconds)
    while ($true) { $value = & $held; if ($value) { return $value }; if ((Get-Date) -gt $end) { return $value }; Start-Sleep -Milliseconds 100 }
}
function Main-Window { [Seen]::FindWindowW('FLUTTER_HOST_WINDOW', 'caney tray main') }
function Other-Window { [Seen]::FindWindowW([NullString]::Value, 'caney other') }
function State {
    $window = Main-Window
    if ($window -eq [IntPtr]::Zero -or -not [Seen]::IsWindowVisible($window)) { 'hidden' }
    elseif ([Seen]::IsIconic($window)) { 'minimised' }
    elseif ([Seen]::IsZoomed($window)) { 'maximised' }
    else { 'on the screen' }
}
function Away { (State) -in 'hidden', 'minimised' }
function In-Front([IntPtr]$window) { $window -ne [IntPtr]::Zero -and [Seen]::GetForegroundWindow() -eq $window }
# Down arrow, Home and the Windows key are of the keyboard's extended ones.
function Key([byte]$key, [switch]$Up) {
    $flags = 0
    if ($key -in 0x24, 0x28, 0x5B) { $flags = 1 }
    if ($Up) { $flags = $flags -bor 2 }
    [Seen]::keybd_event($key, 0, $flags, [IntPtr]::Zero)
}
# Each key down, then each up in turn; -Hold 0 sends them all at once, as a quick tap. A key goes to whatever is in front: none is
# pressed unless that is $window.
function Press([IntPtr]$window, [byte[]]$keys, [int]$Hold = 100) {
    $down = @()
    try {
        foreach ($key in $keys) {
            if (-not (In-Front $window)) { throw 'the window the key is for is not in front' }
            Key $key
            $down = @($key) + $down
            if ($Hold) { Start-Sleep -Milliseconds $Hold }
        }
    } finally { foreach ($key in $down) { Key $key -Up } }
}
function Mouse([uint32]$flags) { [Seen]::mouse_event($flags, 0, 0, 0, [IntPtr]::Zero) }
function Click([int]$x, [int]$y) {
    $null = [Seen]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 200
    Mouse 2; Start-Sleep -Milliseconds 60; Mouse 4
}
function Middle($element) { $at = $element.Current.BoundingRectangle; [int]($at.X + $at.Width / 2), [int]($at.Y + $at.Height / 2) }
function Click-On($element) { $x, $y = Middle $element; Click $x $y }
function Click-Button {
    $window = Main-Window
    $box = [Seen]::MinimizeButton($window)
    $x = [int](($box.Left + $box.Right) / 2); $y = [int](($box.Top + $box.Bottom) / 2)
    if (-not (In-Front $window) -or [Seen]::At($x, $y) -ne $window) { throw 'the minimise button is not in front to be clicked' }
    Click $x $y
}
# In front without a key: a process in the background may be refused it, and then gets it by a click on the title bar, once the window is
# over the others (made topmost and then not).
function Front([IntPtr]$window) {
    $null = [Seen]::SetForegroundWindow($window)
    Start-Sleep -Milliseconds 200
    if (-not (In-Front $window)) {
        # SWP_NOSIZE, SWP_NOMOVE and SWP_NOACTIVATE.
        foreach ($after in -1, -2) { $null = [Seen]::SetWindowPos($window, [IntPtr]$after, 0, 0, 0, 0, 0x13) }
        $box = New-Object Seen+Box; $null = [Seen]::GetWindowRect($window, [ref]$box)
        $x = [int](($box.Left + $box.Right) / 2); $y = $box.Top + 12
        if ([Seen]::At($x, $y) -eq $window) { Click $x $y; Start-Sleep -Milliseconds 200 }
    }
    if (-not (In-Front $window)) { throw 'the window could not be put in front' }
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
$flyouts = 'TopLevelWindowForOverflowXamlIsland', 'NotifyIconOverflowWindow'
# The icon, on the taskbar or behind its arrow, which is opened then.
function Find-Icon {
    foreach ($top in Get-Tops (@('Shell_TrayWnd') + $flyouts)) { $icon = Find-Named $top '^caney test, '; if ($icon) { return $icon } }
    foreach ($bar in Get-Tops 'Shell_TrayWnd') { $arrow = Find-Named $bar 'hidden icons'; if ($arrow) { Click-On $arrow; Start-Sleep -Milliseconds 700 } }
    foreach ($top in Get-Tops $flyouts) { $icon = Find-Named $top '^caney test, '; if ($icon) { return $icon } }
}
# A toast that is on the screen, or nothing.
function Toast {
    $window = [IntPtr]::Zero
    while (($window = [Seen]::FindWindowExW([IntPtr]::Zero, $window, 'Windows.UI.Core.CoreWindow', 'New notification')) -ne [IntPtr]::Zero) {
        $cloaked = 0; $null = [Seen]::DwmGetWindowAttribute($window, 14, [ref]$cloaked, 4)
        $box = New-Object Seen+Box
        if ([Seen]::IsWindowVisible($window) -and $cloaked -eq 0 -and [Seen]::GetWindowRect($window, [ref]$box) -and $box.Bottom -gt $box.Top) { return $box }
    }
}

$folder = Join-Path $env:TEMP "caney-desktop-minimize-$PID"
New-Item -ItemType Directory $folder | Out-Null
$log = Join-Path $folder 'tray.txt'
function Said([string]$want) { Wait-Until 10 { Get-Content $log -ErrorAction SilentlyContinue | Where-Object { $_ -match $want } } }
# What the app wrote is the proof that what was done to it arrived: a mark before, and what came after it.
function Mark { @(Get-Content $log -ErrorAction SilentlyContinue).Count }
function Since([int]$mark) { @(Get-Content $log -ErrorAction SilentlyContinue | Select-Object -Skip $mark) }
function Unwritten([int]$mark, [string[]]$wanted) {
    $lines = @(Since $mark)
    $wanted | Where-Object { -not ($lines -match $_) } | Select-Object -First 1
}
# The first of $wanted that no line since $mark matches, after up to 8 s; nothing where all are there.
function Missing([int]$mark, [string[]]$wanted) {
    $null = Wait-Until 8 { -not (Unwritten $mark $wanted) }
    Unwritten $mark $wanted
}
# The lines since $mark that tell of the window.
function Heard([int]$mark) { (@(Since $mark) -match '^(heard|window|minimizeHides) |, in front: ' -replace '^heard ', '') -join ', ' }
# A minimise that reached the window; and anything that changes a maximised one.
$minimised = '^heard (command minimize|size minimised)$'
$unmaximised = '^heard size (restored|minimised)$'

$env:CANEY_DESKTOP_MAIN = 'dart'
$env:CANEY_DESKTOP_TRAY = $folder
$env:CANEY_DESKTOP_MINIMIZE = '1'
# A later start hands its word to the app that runs, and ends.
function Second([string]$word) {
    $second = Start-Process $App -ArgumentList $word -PassThru
    $null = $second.Handle
    if (-not $second.WaitForExit(15000)) { $second.Kill(); throw "the start with '$word' did not end" }
}
# The window on the screen, in front, at the top left.
function Ready([switch]$Maximised) {
    if (Away) { Second 'open'; $null = Wait-Until 10 { -not (Away) } }
    if (Away) { throw 'the window could not be brought back' }
    $window = Main-Window
    $null = [Seen]::ShowWindow($window, 9)
    if ([Seen]::IsZoomed($window)) { $null = [Seen]::ShowWindow($window, 9) }
    # Its size is kept.
    $null = [Seen]::SetWindowPos($window, [IntPtr]::Zero, 40, 40, 0, 0, 0x5)
    if ($Maximised) { $null = [Seen]::ShowWindow($window, 3) }
    Front $window
    Start-Sleep -Milliseconds 700
    $want = if ($Maximised) { 'maximised' } else { 'on the screen' }
    if ((State) -ne $want) { throw "to begin with the window is not $want but $(State)" }
}
# Brings back those of $windows that have been minimised since, the one that was over the others last. One that its app has
# hidden meanwhile is the app's to show.
function Restore-Windows([IntPtr[]]$windows) {
    $minimised = { $windows | Where-Object { [Seen]::IsWindowVisible($_) -and [Seen]::IsIconic($_) } }
    $back = @(& $minimised)
    [array]::Reverse($back)
    foreach ($window in $back) { $null = [Seen]::ShowWindowAsync($window, 9) }
    Start-Sleep -Milliseconds 500
    $left = @(& $minimised)
    if ($left) { $script:not++; Write-Output "NOT put back: $($left.Count) windows stay minimised" }
}
# Does $do to a window that is ready, and judges it once the app has written a line for each of $wanted. -All: $do may minimise other
# windows, which are brought back.
function Case([string]$name, [string]$meant, [string[]]$wanted, [scriptblock]$do, [switch]$Maximised, [switch]$All) {
    $script:also = ''
    $standing = @()
    try {
        Ready -Maximised:$Maximised
        if ($All) { $standing = [Seen]::Standing() }
        $mark = Mark
        & $do
        $missing = Missing $mark $wanted
        Start-Sleep -Milliseconds 1500
        if ($missing) { throw "the app wrote no line /$missing/; it wrote: $(Heard $mark); the window: $(State)" }
        Say "$name$script:also [$(Heard $mark)]" $meant (State)
    } catch { Skip-Case "$name$script:also" $_.Exception.Message }
    finally { if ($All) { Restore-Windows $standing } }
}
# A key that minimises every window, and whether it did that to the other program's.
function Press-All([byte[]]$keys) {
    $null = [Seen]::ShowWindow((Other-Window), 9); Front (Main-Window); Start-Sleep -Milliseconds 500
    Press (Main-Window) $keys
    Start-Sleep -Milliseconds 1000
    $script:also = " (the other program's window minimised: $([Seen]::IsIconic((Other-Window))))"
}
# The window is minimised by its button and, once it is hidden, brought back by $do, of which the app writes $wanted.
function Raise([string]$name, [string]$meant, [string]$wanted, [scriptblock]$do, [switch]$Maximised) {
    try {
        Ready -Maximised:$Maximised
        $mark = Mark
        Click-Button
        if (Missing $mark $minimised) { throw "the click on the button did not reach the window: $(State)" }
        if (-not (Wait-Until 5 { (State) -eq 'hidden' })) { Say "$name, hidden by the button first [$(Heard $mark)]" 'hidden' (State); return }
        $mark = Mark
        & $do
        $missing = Missing $mark $wanted
        if ($missing) { throw "the app wrote no line /$missing/; it wrote: $(Heard $mark); the window: $(State)" }
        $null = Wait-Until 8 { -not (Away) }
        Start-Sleep -Milliseconds 700
        $front = In-Front (Main-Window)
        Say "$name (in front: $front) [$(Heard $mark)]" $meant (State)
    } catch { Skip-Case $name $_.Exception.Message }
}

$advanced = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
$shaking = (Get-ItemProperty $advanced).DisallowShaking
$icons = 'HKCU:\Control Panel\NotifyIconSettings'
$script:promoted = @()
$script:screen = $null
# The app's icon onto the taskbar; what was there is kept, to be put back.
function Set-Promoted {
    foreach ($entry in Get-ChildItem $icons -ErrorAction SilentlyContinue) {
        $was = Get-ItemProperty $entry.PSPath
        if ($was.ExecutablePath -notlike '*caney_desktop_test.exe') { continue }
        $script:promoted += @{ At = $entry.PSPath; Was = $was.IsPromoted }
        Set-ItemProperty $entry.PSPath IsPromoted 1 -Type DWord
    }
}
# A number of the registry as it was: $null where there was none.
function Restore-Value([string]$at, [string]$name, $was) {
    if ($null -eq $was) { Remove-ItemProperty $at $name -ErrorAction SilentlyContinue } else { Set-ItemProperty $at $name $was -Type DWord }
}
function Screen-Size { "$([Seen]::GetSystemMetrics(0))x$([Seen]::GetSystemMetrics(1))" }
function Restore-Screen {
    if (-not $script:screen -or (Screen-Size) -eq ($script:screen -join 'x')) { return }
    Set-DisplayResolution -Width $script:screen[0] -Height $script:screen[1] -Force | Out-Null
    if (-not (Wait-Until 10 { (Screen-Size) -eq ($script:screen -join 'x') })) { throw "the screen stays at $(Screen-Size)" }
}
# One thing that cannot be put back does not keep the others from it.
function Put-Back([string]$what, [scriptblock]$do) {
    try { & $do } catch { $script:not++; Write-Output "NOT put back: ${what}: $($_.Exception.Message)" }
}

$process = $null
$other = $null
try {
    $process = Start-Process $App -PassThru
    $null = $process.Handle
    if (-not (Said '^ready$')) { throw 'the app did not start' }
    if (-not (Said '^tray shown$')) { throw 'the tray did not take the icon' }
    # Another program's window, for what minimises all but one.
    $form = "Add-Type -A System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = 'caney other'; `$f.StartPosition = 'Manual'; " +
        "`$f.Left = 700; `$f.Top = 60; `$f.Width = 420; `$f.Height = 300; [void]`$f.ShowDialog()"
    # Its console is hidden by its own switch: one hidden by Start-Process would hide the form too.
    $other = Start-Process powershell -ArgumentList '-NoProfile', '-WindowStyle', 'Hidden', '-Command', $form -PassThru
    if (-not (Wait-Until 15 { (Other-Window) -ne [IntPtr]::Zero })) { throw 'the second program made no window' }

    Case "the title bar's minimise button" 'hidden' $minimised { Click-Button }
    Case "the window's menu, Alt+Space then N" 'hidden' $minimised {
        Press (Main-Window) 0x12, 0x20; Start-Sleep -Milliseconds 500; Press (Main-Window) 0x4E
    }
    Case "the taskbar's button of the window in front" 'hidden' $minimised {
        $button = $null
        foreach ($bar in Get-Tops 'Shell_TrayWnd') { $button = Find-Named $bar '^caney tray main' }
        if (-not $button) { throw 'no button of its name on the taskbar' }
        if (-not (In-Front (Main-Window))) { throw 'the window is no longer in front' }
        Click-On $button
    }
    Case 'Win+Down' 'hidden' $minimised { Press (Main-Window) 0x5B, 0x28 }
    Case 'Win+Down, a quick tap' 'hidden' $minimised { Press (Main-Window) 0x5B, 0x28 -Hold 0 }
    Case 'Win+Down on a maximised window' 'on the screen' $unmaximised { Press (Main-Window) 0x5B, 0x28 } -Maximised
    Case 'Win+Down twice from maximised' 'hidden' '^heard size restored$', '^heard size minimised$' {
        Press (Main-Window) 0x5B, 0x28; Start-Sleep -Milliseconds 700; Press (Main-Window) 0x5B, 0x28
    } -Maximised
    Case 'Win+D, show desktop' 'minimised' $minimised { Press-All 0x5B, 0x44 } -All
    Case 'Win+M, minimise all' 'minimised' $minimised { Press-All 0x5B, 0x4D } -All
    Case 'Win+Home with another window in front' 'minimised' $minimised {
        $null = [Seen]::ShowWindow((Other-Window), 9); Front (Other-Window); Start-Sleep -Milliseconds 500
        Press (Other-Window) 0x5B, 0x24
    } -All
    Set-ItemProperty $advanced DisallowShaking 0 -Type DWord
    Case 'a shake of another window by its title bar' 'minimised' $minimised {
        $null = [Seen]::ShowWindow((Other-Window), 9); Front (Other-Window); Start-Sleep -Milliseconds 500
        $wide = [Seen]::GetSystemMetrics(0) - 1; $high = [Seen]::GetSystemMetrics(1) - 1
        $null = [Seen]::SetCursorPos(850, 75); Start-Sleep -Milliseconds 200
        if ([Seen]::At(850, 75) -ne (Other-Window)) { throw "the other program's title bar is not under the pointer" }
        Mouse 2
        try {
            foreach ($turn in 1..10) {
                $x = if ($turn % 2) { 1000 } else { 700 }
                # MOUSEEVENTF_MOVE and ABSOLUTE, in 65535ths of the screen.
                [Seen]::mouse_event(0x8001, [uint32]($x * 65535 / $wide), [uint32](75 * 65535 / $high), 0, [IntPtr]::Zero)
                Start-Sleep -Milliseconds 60
            }
        } finally { Mouse 4 }
    } -All
    Case "the app's own minimize" 'minimised' '^start own ', '^heard size minimised$' { Second 'own' }
    Case "another program's ShowWindow(SW_MINIMIZE)" 'minimised' '^heard size minimised$' { $null = [Seen]::ShowWindow((Main-Window), 6) }
    Case "the button, with minimizeHides set off" 'minimised' '^minimizeHides false$', $minimised {
        Second 'off'
        if (-not (Said '^minimizeHides false$')) { throw 'the app did not set it off' }
        Click-Button
    }
    Second 'on'
    if (-not (Said '^minimizeHides true$')) { throw 'the app did not set minimizeHides on again' }

    Raise 'raised by a click on the tray icon' 'on the screen' '^icon clicked, in front: ' {
        $icon = Find-Icon
        if (-not $icon) { throw 'no icon found' }
        Click-On $icon
    }
    Raise 'raised by a second start' 'on the screen' '^raised by a start, in front: ' { Second 'open' }
    Raise 'raised by a click on a notice' 'on the screen' '^notice chosen, in front: ' {
        Second 'notice'
        if (-not (Wait-Until 10 { Toast })) { throw 'no notice came up' }
        # It slides in.
        Start-Sleep -Milliseconds 900
        $at = Toast
        if (-not $at) { throw 'the notice was gone' }
        Click ([int](($at.Left + $at.Right) / 2)) ($at.Bottom - 70)
    }
    Raise 'maximised, minimised and raised by a second start' 'maximised' '^raised by a start, in front: ' { Second 'open' } -Maximised
    # Both clicks have to reach the app: with neither, the window is on the screen all the same.
    Case 'raised by the tray at once after the button' 'on the screen' $minimised, '^icon clicked, in front: ' {
        # An icon behind the arrow takes too long to reach: it is put on the taskbar first.
        Set-Promoted
        Start-Sleep -Seconds 2
        $icon = $null
        foreach ($bar in Get-Tops 'Shell_TrayWnd') { $icon = Find-Named $bar '^caney test, ' }
        if (-not $icon) { throw 'the icon is not on the taskbar' }
        $x, $y = Middle $icon
        Click-Button
        $null = [Seen]::SetCursorPos($x, $y); Mouse 2; Mouse 4
    }

    try {
        Ready
        $mark = Mark
        Click-Button
        if (Missing $mark $minimised, '^window false$') { throw "the button did not hide it: $(State)" }
        if ((Screen-Size) -eq '1024x768') { throw 'the screen is at 1024x768 already: no change to make' }
        $script:screen = [Seen]::GetSystemMetrics(0), [Seen]::GetSystemMetrics(1)
        try {
            Set-DisplayResolution -Width 1024 -Height 768 -Force | Out-Null
            if (-not (Wait-Until 10 { (Screen-Size) -eq '1024x768' })) { throw "the screen did not change: $(Screen-Size)" }
            Start-Sleep -Seconds 3
            Say 'hidden, then the screen changes its resolution' 'hidden' (State)
            $mark = Mark
            Second 'open'
            if (Missing $mark '^raised by a start, in front: ') { throw 'the app was not asked to raise it' }
            $null = Wait-Until 8 { -not (Away) }
            $box = New-Object Seen+Box; $null = [Seen]::GetWindowRect((Main-Window), [ref]$box)
            $where = if (-not (Away) -and $box.Left -ge -8 -and $box.Top -ge 0 -and $box.Left -lt 1024 -and $box.Top -lt 768) { 'on the screen' }
                else { "$(State), at $($box.Left),$($box.Top)" }
            Say 'and raised after that, its top left corner' 'on the screen' $where
        } finally { Put-Back 'the resolution' { Restore-Screen } }
    } catch { Skip-Case 'a change of screens while hidden' $_.Exception.Message }

    if ($Lock) {
        try {
            Ready
            $mark = Mark
            if (-not [Seen]::LockWorkStation()) { throw 'it did not lock' }
            $session = (Get-Process -Id $PID).SessionId
            if (-not (Wait-Until 10 { Get-Process LogonUI -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session } })) {
                throw 'no lock screen came up'
            }
            Start-Sleep -Seconds 4
            Say "the session is locked (and stays so: unlock it) [$(Heard $mark)]" 'on the screen' (State)
        } catch { Skip-Case 'a lock' $_.Exception.Message }
    } else {
        Skip-Case 'a lock' 'without -Lock'
    }
} catch {
    Skip-Case 'the rest of the round' $_.Exception.Message
} finally {
    foreach ($one in $script:promoted) { Put-Back "IsPromoted of $($one.At)" { Restore-Value $one.At 'IsPromoted' $one.Was } }
    Put-Back 'DisallowShaking' { Restore-Value $advanced 'DisallowShaking' $shaking }
    Put-Back 'the resolution' { Restore-Screen }
    Put-Back "the other program" { if ($other -and -not $other.HasExited) { $other.Kill() } }
    Put-Back 'the app' {
        if (-not $process -or $process.HasExited) { return }
        try { Second 'quit' } finally { if (-not $process.WaitForExit(15000)) { $process.Kill() } }
    }
    Put-Back $folder { Remove-Item -Recurse -Force $folder }
}
Write-Output "DONE ok $script:ok not $script:not not-run $script:notRun"
if ($script:not -or $script:notRun) { exit 1 }
exit 0
