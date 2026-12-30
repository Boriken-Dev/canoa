# With the person of this computer present, as it opens windows on their screen: the test app's two windows (app/lib/places_check.dart)
# open again in the size and place they were left in, maximised too, and come into sight when their display is gone. It moves only the
# app's own windows, by their handles, and reads the displays there are. Nothing is asked of the person but to leave the windows alone
# for the half minute it takes.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/places.ps1 -Shown
#
# With a second display of another scale the windows are taken there as well; with one display that is said, and not checked.
param([string]$App, [switch]$Shown)
$ErrorActionPreference = 'Stop'
if (-not $Shown) { 'could not run: it opens windows on this screen. Start it with -Shown where that is wanted.'; exit 2 }
. "$PSScriptRoot\built_app.ps1"
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class Places {
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] struct Info { public int Size; public Rect Monitor, Work; public uint Flags; }
  delegate bool Each(IntPtr monitor, IntPtr dc, IntPtr rect, IntPtr data);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string kind, string title);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int w, int h, uint flags);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr window, int how);
  [DllImport("user32.dll")] static extern bool IsZoomed(IntPtr window);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, Each each, IntPtr data);
  [DllImport("user32.dll")] static extern bool GetMonitorInfoW(IntPtr monitor, ref Info info);
  [DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr monitor, int kind, out uint x, out uint y);
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
  // Per monitor, version 2: the numbers are the screen's own pixels, as the app's are.
  public static void Physical() { SetThreadDpiAwarenessContext(new IntPtr(-4)); }
  // The visible window of the process with this title.
  public static IntPtr Find(uint process, string title) {
    IntPtr at = IntPtr.Zero;
    while ((at = FindWindowExW(IntPtr.Zero, at, null, title)) != IntPtr.Zero) {
      uint owner; GetWindowThreadProcessId(at, out owner);
      if (owner == process && IsWindowVisible(at)) return at;
    }
    return IntPtr.Zero;
  }
  public static string Get(IntPtr window) { Rect r; GetWindowRect(window, out r); return r.Left + " " + r.Top + " " + (r.Right - r.Left) + " " + (r.Bottom - r.Top); }
  public static void Put(IntPtr window, int x, int y, int w, int h) { SetWindowPos(window, IntPtr.Zero, x, y, w, h, 0x14); }
  public static void Maximise(IntPtr window) { ShowWindow(window, 3); }
  public static bool Maximised(IntPtr window) { return IsZoomed(window); }
  public static void Close(IntPtr window) { PostMessageW(window, 0x10, IntPtr.Zero, IntPtr.Zero); }
  // "left top width height dpi" of each display's work area.
  public static string[] Displays() {
    var all = new List<string>();
    EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, (m, d, r, n) => {
      var info = new Info(); info.Size = Marshal.SizeOf(typeof(Info)); GetMonitorInfoW(m, ref info);
      uint x, y; GetDpiForMonitor(m, 0, out x, out y);
      all.Add(info.Work.Left + " " + info.Work.Top + " " + (info.Work.Right - info.Work.Left) + " " + (info.Work.Bottom - info.Work.Top) + " " + x);
      return true;
    }, IntPtr.Zero);
    return all.ToArray();
  }
}
'@
[Places]::Physical()
$folder = Join-Path $env:TEMP "caney-places-$PID"
New-Item -ItemType Directory $folder | Out-Null
$store = Join-Path $folder 'places.json'
$script:passed = 0; $script:failed = 0
$script:process = $null

function Check([string]$what, [bool]$held, [string]$seen = '') {
    if ($held) { $script:passed++; "ok   $what" } else { $script:failed++; "FAIL $what ($seen)" }
}
function Window([string]$name) { [Places]::Find($script:process.Id, "caney places $name") }
function Rect([string]$name) { [Places]::Get((Window $name)) }
function Start-App {
    Remove-Item (Join-Path $folder 'views.json') -ErrorAction Ignore
    $env:CANEY_DESKTOP_PLACES = $folder
    $script:process = Start-Process -FilePath $App -PassThru
    $null = $script:process.Handle
    $until = (Get-Date).AddSeconds(30)
    while ((Window 'main') -eq [IntPtr]::Zero -or (Window 'side') -eq [IntPtr]::Zero) {
        if ($script:process.HasExited) { throw 'the app ended' }
        if ((Get-Date) -gt $until) { throw 'the app did not show its windows' }
        Start-Sleep -Milliseconds 100
    }
    Start-Sleep -Milliseconds 1200
}
function Stop-App {
    [Places]::Close((Window 'main'))
    if (-not $script:process.WaitForExit(10000)) { throw 'the app did not end when its main window closed' }
    if ($script:process.ExitCode -ne 0) { throw "exit code $($script:process.ExitCode)" }
}
# The size the app drew, in logical pixels, of the main or the side window.
function Drawn([string]$name) {
    $it = (Get-Content (Join-Path $folder 'views.json') -Raw | ConvertFrom-Json)."caney places $name"
    "$([math]::Round($it[0])) $([math]::Round($it[1]))"
}

try {
    $displays = [Places]::Displays()
    "displays (left top width height dpi): $($displays -join ' | ')"
    Start-App
    Check 'the first start opens in the sizes asked for' (("$(Drawn 'main') / $(Drawn 'side')") -eq '700 500 / 420 320') "$(Drawn 'main') / $(Drawn 'side')"
    Stop-App
    Start-App
    $left, $top = ($displays[0] -split ' ')[0..1] | ForEach-Object { [int]$_ }
    [Places]::Put((Window 'main'), $left + 210, $top + 120, 901, 641)
    [Places]::Put((Window 'side'), $left + 40, $top + 60, 611, 433)
    Start-Sleep -Milliseconds 800
    $main = Rect 'main'; $side = Rect 'side'
    Stop-App
    $kept = Get-Content $store -Raw
    foreach ($time in 1..3) {
        Start-App
        Check "start $time after they were moved: the same places and sizes" (((Rect 'main') -eq $main) -and ((Rect 'side') -eq $side)) "$(Rect 'main') / $(Rect 'side'), left at $main / $side"
        Stop-App
    }
    Check 'the store says the same after them' ((Get-Content $store -Raw) -eq $kept) (Get-Content $store -Raw)

    Start-App
    [Places]::Maximise((Window 'main'))
    Start-Sleep -Milliseconds 800
    Stop-App
    Start-App
    Check 'a maximised window opens maximised' ([Places]::Maximised((Window 'main'))) (Rect 'main')
    $json = Get-Content $store -Raw | ConvertFrom-Json
    Check '... and keeps the size and place it goes back to' (((ConvertTo-Json $json.main.size -Compress) -eq (ConvertTo-Json ($kept | ConvertFrom-Json).main.size -Compress)) -and ((ConvertTo-Json $json.main.at -Compress) -eq (ConvertTo-Json ($kept | ConvertFrom-Json).main.at -Compress))) (Get-Content $store -Raw)
    Stop-App

    $gone = $kept | ConvertFrom-Json
    $gone.main.at = @(30000, 200)
    $gone.windows.side.at = @(-30000, -9000)
    Set-Content $store (ConvertTo-Json $gone -Depth 5 -Compress) -NoNewline
    Start-App
    foreach ($name in 'main', 'side') {
        $x, $y, $w, $h = (Rect $name) -split ' ' | ForEach-Object { [int]$_ }
        $in = @($displays | Where-Object { $a = $_ -split ' ' | ForEach-Object { [int]$_ }; $x -ge $a[0] -and $y -ge $a[1] -and ($x + $w) -le ($a[0] + $a[2]) -and ($y + $h) -le ($a[1] + $a[3]) })
        Check "the $name window left on a display that is gone is whole in sight" ($in.Count -gt 0) (Rect $name)
    }
    Stop-App

    $other = $displays | Where-Object { ($_ -split ' ')[4] -ne ($displays[0] -split ' ')[4] } | Select-Object -First 1
    if ($other) {
        $a = $other -split ' ' | ForEach-Object { [int]$_ }
        Start-App
        [Places]::Put((Window 'main'), $a[0] + 60, $a[1] + 60, 900, 640)
        Start-Sleep -Milliseconds 800
        # The move to another scale has changed the size: it is set again there.
        [Places]::Put((Window 'main'), $a[0] + 60, $a[1] + 60, 900, 640)
        Start-Sleep -Milliseconds 800
        $main = Rect 'main'; $drawn = Drawn 'main'
        Stop-App
        Start-App
        Check 'on a display of another scale: the same place and size' (((Rect 'main') -eq $main) -and ((Drawn 'main') -eq $drawn)) "$(Rect 'main') ($(Drawn 'main')), left at $main ($drawn)"
        Stop-App
    } else {
        'not checked: a second display of another scale (there is none now)'
    }
} catch {
    $script:failed++
    "FAIL $_"
} finally {
    if ($script:process -and -not $script:process.HasExited) { $script:process.Kill() }
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $folder
}
"$($script:passed) passed, $($script:failed) failed"
if ($script:failed) { exit 1 }
