# Hot restarts the test app under `flutter run` and then drops a file through each window's registered drop target.
#
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/restart.ps1 [-Restarts 3] [-NoAreas]
#        [-Flutter C:\src\flutter-main\bin\flutter.bat]
#
# `flutter run -d windows` (debug, windowing on) builds and starts tool/desktop_test/app with CANEY_DESKTOP_RESTART naming a new
# folder. At each start the app opens its second window and says it is ready; the script then writes `R` to flutter's standard
# input, a hot restart. After the last restart the app (check.dart, runRestartCheck) calls DragEnter and Drop on the target each
# window has, checks that the inner area got the file once, and closes its main window. It passes when every line passes and the
# app's process ends with exit code 0. -NoAreas draws no area: what Flutter's own windowing does across a restart, alone. The pastes
# read a stand-in clipboard: the person's is not touched.
param(
    [int]$Restarts = 3,
    [switch]$NoAreas,
    [string]$Flutter = 'C:\src\flutter-main\bin\flutter.bat'
)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class CaneyProcess {
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int id);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
    [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr handle, out uint code);
    // SYNCHRONIZE and PROCESS_QUERY_LIMITED_INFORMATION: enough to wait for a process and read its exit code.
    public static IntPtr Open(int id) { return OpenProcess(0x00101000, false, id); }
    public static bool Wait(IntPtr handle, int milliseconds) { return WaitForSingleObject(handle, (uint)milliseconds) == 0; }
    public static uint ExitCode(IntPtr handle) { uint code; GetExitCodeProcess(handle, out code); return code; }
}
'@

$folder = Join-Path $env:TEMP "caney-desktop-restart-$PID"
if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
New-Item -ItemType Directory $folder | Out-Null
$log = Join-Path $folder 'flutter.txt'
$starts = Join-Path $folder 'starts.txt'
$results = Join-Path $folder 'results.txt'

$info = New-Object System.Diagnostics.ProcessStartInfo
$info.FileName = $env:ComSpec
$info.Arguments = "/d /c `"`"$Flutter`" run -d windows --debug > `"$log`" 2>&1`""
$info.WorkingDirectory = Join-Path $PSScriptRoot 'app'
$info.UseShellExecute = $false
$info.RedirectStandardInput = $true
$info.EnvironmentVariables['FLUTTER_WINDOWING'] = 'true'
$info.EnvironmentVariables['CANEY_DESKTOP_RESTART'] = $folder
$info.EnvironmentVariables['CANEY_DESKTOP_RESTARTS'] = "$Restarts"
$info.EnvironmentVariables.Remove('CANEY_DESKTOP_CLIPBOARD')
if ($NoAreas) { $info.EnvironmentVariables['CANEY_DESKTOP_AREAS'] = 'none' }
$flutterRun = [System.Diagnostics.Process]::Start($info)

$app = $null
$ok = $false
try {
    function Wait-For([scriptblock]$Done, [int]$Seconds) {
        $deadline = (Get-Date).AddSeconds($Seconds)
        while (-not (& $Done)) {
            if ((Get-Date) -gt $deadline -or $flutterRun.HasExited) { return $false }
            Start-Sleep -Milliseconds 200
        }
        return $true
    }
    function Ready-Count { if (Test-Path $starts) { @(Get-Content $starts).Count } else { 0 } }

    for ($restart = 1; $restart -le $Restarts; $restart++) {
        # The first start includes the build.
        if (-not (Wait-For { (Ready-Count) -ge $restart } $(if ($restart -eq 1) { 900 } else { 120 }))) {
            Write-Output "start ${restart}: the app did not say it was ready"
            break
        }
        if ($null -eq $app) {
            $appId = [int]((@(Get-Content $starts)[0] -split ' ')[2])
            $app = [CaneyProcess]::Open($appId)  # kept open, so its exit code can be read once it ends
        }
        Write-Output "start ${restart}: ready; restarting"
        $flutterRun.StandardInput.Write('R')
        $flutterRun.StandardInput.Flush()
    }
    if (Wait-For { (Test-Path $results) -and (Select-String -Quiet -Path $results -Pattern '^DONE ') } 120) {
        Get-Content $results | ForEach-Object { "  $_" }
    } else {
        Write-Output 'no results'
    }
    if ($null -ne $app -and $app -ne [IntPtr]::Zero) {
        if (-not [CaneyProcess]::Wait($app, 60000)) {
            Write-Output 'the app did not end'
            Stop-Process -Id $appId -Force
            [CaneyProcess]::Wait($app, 10000) | Out-Null
        }
        $code = [CaneyProcess]::ExitCode($app)
        Write-Output ('the app ended with exit code 0x{0:x8}' -f $code)
        $failures = @(Get-Content $results -ErrorAction SilentlyContinue | Where-Object { $_ -like 'FAIL *' })
        $done = @(Get-Content $results -ErrorAction SilentlyContinue | Where-Object { $_ -like 'DONE *' })
        $ok = $code -eq 0 -and $failures.Count -eq 0 -and $done.Count -eq 1
    }
} finally {
    if (-not $flutterRun.WaitForExit(60000)) {
        # flutter run waits on its input when the app did not end: q ends it.
        try { $flutterRun.StandardInput.Write('q'); $flutterRun.StandardInput.Flush() } catch {}
        if (-not $flutterRun.WaitForExit(30000)) { & taskkill.exe /T /F /PID $flutterRun.Id | Out-Null }
    }
    Write-Output '--- flutter run, last lines'
    Get-Content $log -Tail 25 -ErrorAction SilentlyContinue | ForEach-Object { "  $_" }
    Remove-Item -Recurse -Force $folder
}
Write-Output $(if ($ok) { 'restart check: ok' } else { 'restart check: FAILED' })
if (-not $ok) { exit 1 }
