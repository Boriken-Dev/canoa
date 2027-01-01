# Runs the test app's checks of notices on Windows (app/lib/notify_check.dart) and clicks its toast through UI Automation.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/notify.ps1 -Shown
#
# The app shows a few silent toasts titled "caney test" under an application id of the check's own, reads them back from Windows'
# history and takes each away at once. For the click it minimizes its main window and shows one toast; this script finds that
# toast's banner through UI Automation and invokes it, with no pointer and no key. Windows draws no banner while the session is
# locked, a screen saver runs or the person is busy (SHQueryUserNotificationState other than QUNS_ACCEPTS_NOTIFICATIONS): then
# nothing is invoked, and the app makes the click as Windows does, through the delegate's proxy from a thread of the MTA.
#
# With -ByHand a person clicks the toasts, each within 40 seconds: only that shows what a real click does to the window, and a click that
# does not come fails. After the first one four more come, with the app's window behind a green one of another program, and minimized behind it. Windows Server 2025 shows UI
# Automation no banner, and needs it.
#
# Whatever happens, the script ends by taking away the id's toasts, its key under HKCU\Software\Classes\AppUserModelId and Windows'
# record of it, and shows the registry query that proves both gone. The person's own settings and other apps' notices are not touched.
# It passes when every line of the app's results passes, the app ends with exit code 0 and nothing of the id is left.
#
# The app is given an icon of the check's own (a PNG in its folder, CANEY_DESKTOP_NOTIFY_ICON): while the toast to click is shown
# this script reads the id's IconUri back and compares it with that path; after the run it finds neither key, so no IconUri.
#
# The app runs twice: with the runner's own main window, then with CANEY_DESKTOP_MAIN=dart, where the runner makes no view and the
# app makes its main window in Dart. Each run also starts the app again from itself with its environment (a child), which shows and
# withdraws a notice, leaves one shown and ends. -Main runner or -Main dart runs one of the two.
param(
    [switch]$ByHand,
    [ValidateSet('runner', 'dart')][string[]]$Main = @('runner', 'dart'),
    [string]$Id = "caney.test.desktop-check-$PID",
    [string]$App,
    [switch]$Shown
)
$ErrorActionPreference = 'Stop'
if (-not $Shown) { 'could not run: it opens windows on this screen. Start it with -Shown where that is wanted.'; exit 2 }
. "$PSScriptRoot\built_app.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
public static class CaneyNotify {
    [DllImport("shell32.dll")] public static extern int SHQueryUserNotificationState(out int state);
}
'@

$keys = @("HKCU:\Software\Classes\AppUserModelId\$Id", "HKCU:\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\$Id")
$folder = Join-Path $env:TEMP "caney-desktop-notify-$PID"

# Another program's window, over the others as it opens: it writes its handle to there.txt.
function Start-Cover([string]$kind) {
    $code = 'Add-Type -AssemblyName System.Windows.Forms; $f = [Windows.Forms.Form]@{ Text = "another program"; BackColor = "DarkGreen"; StartPosition = "Manual"; Width = 1000; Height = 700 };' +
        "if ('$kind' -eq 'maximized') { `$f.WindowState = 'Maximized' };" +
        "`$there = '$(Join-Path $folder 'there')';" +
        '$f.Add_Shown({ $f.TopMost = $true; $f.TopMost = $false; [IO.File]::WriteAllText("$there.part", [string]$f.Handle); [IO.File]::Move("$there.part", "$there.txt") }); [void]$f.ShowDialog()'
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))
    return Start-Process powershell "-NoProfile -WindowStyle Hidden -EncodedCommand $encoded" -PassThru
}
# The clicks after the first, as the app names them.
function Watch-Hand($process) {
    $cover = $null
    $hand = Join-Path $folder 'hand.txt'
    $deadline = (Get-Date).AddMinutes(6)
    try {
        while (-not $process.HasExited -and (Get-Date) -lt $deadline -and -not (Test-Path (Join-Path $folder 'hand-done.txt'))) {
            if (Test-Path $hand) {
                $kind, $say = (Get-Content -Raw $hand).Trim().Split('|')
                Remove-Item $hand
                if ($cover) { Stop-Process -Id $cover.Id -Force }
                $cover = Start-Cover $kind
                Write-Output ">> $say"
            }
            Start-Sleep -Milliseconds 100
        }
    } finally {
        if ($cover) { Stop-Process -Id $cover.Id -Force -ErrorAction SilentlyContinue }
    }
}
$ok = $true
foreach ($mode in $Main) {
    Write-Output "--- the main window: $(if ($mode -eq 'dart') { 'made in Dart' } else { "the runner's" })"
    if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
    New-Item -ItemType Directory $folder | Out-Null
    $icon = Join-Path $folder 'icon.png'
    $bitmap = New-Object System.Drawing.Bitmap 64, 64
    [System.Drawing.Graphics]::FromImage($bitmap).Clear([System.Drawing.Color]::FromArgb(255, 200, 40, 40))
    $bitmap.Save($icon, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    $iconRead = $false
    $passed = $false
    try {
        $env:CANEY_DESKTOP_NOTIFY = $folder
        $env:CANEY_DESKTOP_NOTIFY_ID = $Id
        $env:CANEY_DESKTOP_NOTIFY_ICON = $icon
        $env:CANEY_DESKTOP_NOTIFY_HAND = $(if ($ByHand) { '1' } else { $null })
        $env:CANEY_DESKTOP_MAIN = $(if ($mode -eq 'dart') { 'dart' } else { $null })
        $process = Start-Process -FilePath $App -PassThru
        $ready = Join-Path $folder 'click-ready.txt'
        $deadline = (Get-Date).AddSeconds(60)
        while (-not (Test-Path $ready) -and -not $process.HasExited -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
        $said = 'the app did not show its toast to click'
        if (Test-Path $ready) {
            $written = (Get-ItemProperty -Path $keys[0] -Name IconUri -ErrorAction SilentlyContinue).IconUri
            $iconRead = $written -eq $icon
            Write-Output "IconUri read back: $(if ($null -eq $written) { 'none' } else { $written }) ($(if ($iconRead) { 'the icon given' } else { 'NOT the icon given' }))"
            $state = 0
            [CaneyNotify]::SHQueryUserNotificationState([ref]$state) | Out-Null
            if ($ByHand) {
                Write-Output '>> Click the toast "caney test: click" now'
                $deadline = (Get-Date).AddSeconds(40)
                while (-not $process.HasExited -and (Get-Date) -lt $deadline -and -not (Test-Path (Join-Path $folder 'clicked.txt'))) { Start-Sleep -Milliseconds 100 }
                $said = 'left to a person'
            } elseif ($state -ne 5) {
                $said = "SHQueryUserNotificationState is $state, not 5 (QUNS_ACCEPTS_NOTIFICATIONS): Windows draws no banner to invoke"
            } else {
                $said = 'no banner of the toast was found through UI Automation'
                $root = [Windows.Automation.AutomationElement]::RootElement
                $named = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ClassNameProperty, 'Windows.UI.Core.CoreWindow')
                $deadline = (Get-Date).AddSeconds(10)
                while ((Get-Date) -lt $deadline) {
                    $found = $null
                    foreach ($window in $root.FindAll([Windows.Automation.TreeScope]::Children, $named)) {
                        foreach ($element in $window.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)) {
                            $name = $element.Current.Name
                            if ($name -like '*caney test*' -and $name -like '*click*') {
                                $pattern = $null
                                if ($element.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) { $found = $pattern; break }
                            }
                        }
                        if ($found) { break }
                    }
                    if ($found) {
                        $found.Invoke()
                        $said = 'its banner was invoked through UI Automation'
                        break
                    }
                    Start-Sleep -Milliseconds 200
                }
            }
        }
        # Under its name once it is whole: the app reads it as soon as it is there.
        Set-Content -Path (Join-Path $folder 'click-done.part') -Value $said
        Rename-Item -Path (Join-Path $folder 'click-done.part') -NewName 'click-done.txt'
        Write-Output "click: $said"
        if ($ByHand) { Watch-Hand $process }
        if (-not $process.WaitForExit(120000)) {
            Stop-Process -Id $process.Id -Force
            Write-Output 'the app did not end; stopped'
        }
        $results = @(Get-Content -Encoding UTF8 (Join-Path $folder 'results.txt') -ErrorAction SilentlyContinue)
        $results | ForEach-Object { "  $_" }
        $fails = @($results | Where-Object { $_ -like 'FAIL *' })
        $done = @($results | Where-Object { $_ -like 'DONE *' })
        Write-Output "the app ended with exit code $($process.ExitCode)"
        $passed = $fails.Count -eq 0 -and $done.Count -eq 1 -and $process.ExitCode -eq 0 -and $iconRead
    } finally {
        # What the app should have taken away itself, taken away again whatever happened to it.
        try {
            [void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
            [Windows.UI.Notifications.ToastNotificationManager]::History.Clear($Id)
        } catch {}
        foreach ($key in $keys) { if (Test-Path $key) { Remove-Item -Recurse -Force $key; Write-Output "removed a key the app left: $key" } }
        Remove-Item -Recurse -Force $folder
        $env:CANEY_DESKTOP_MAIN = $null
        $env:CANEY_DESKTOP_NOTIFY_ICON = $null
        $env:CANEY_DESKTOP_NOTIFY_HAND = $null
    }
    if (-not $passed) { $ok = $false }
}
$left = @(foreach ($key in $keys) { $name = $key -replace '^HKCU:', 'HKCU'; cmd.exe /d /c "reg query `"$name`" >nul 2>&1"; if ($LASTEXITCODE -eq 0) { $key } })
Write-Output "reg query of the id's two keys: $(if ($left.Count -eq 0) { 'neither is there, so no IconUri' } else { "left: $left" })"
if ($left.Count -gt 0) { $ok = $false }
Write-Output $(if ($ok) { 'notify check: ok' } else { 'notify check: FAILED' })
if (-not $ok) { exit 1 }
