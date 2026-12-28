# Runs the test app many times at once as an app that runs once (app/lib/tray_check.dart), and looks who is first: on a desktop of its own that is
# never shown, with nothing put in the tray. Checked: of the starts together one is first and every other is handed over with its words; a first
# that quits slowly is followed by the start made meanwhile; a first that is killed is followed too; one that hangs is said to. Last, a program with
# fewer rights (a low integrity level) has the name: a start says so, and sends it nothing.
#
#   flutter build windows        (in tool/desktop_test/app, with windowing on)
#   powershell -ExecutionPolicy Bypass -File tool/desktop_test/one_app.ps1 [-Rounds 5]
param([string]$App, [int]$Rounds = 5, [int]$Starts = 10)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\built_app.ps1"
. "$PSScriptRoot\own_desktop.ps1"
$script:failed = 0
function Check([string]$name, [bool]$ok) { if ($ok) { "PASS $name" } else { $script:failed++; "FAIL $name" } }
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Halt {
    [DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr process);
    [DllImport("ntdll.dll")] public static extern int NtResumeProcess(IntPtr process);
}
'@
$name = "caney-one-$PID"
$desktop = [CaneyDesktop]::NewDesktop($name)
$env:CANEY_DESKTOP_MAIN = 'dart'
$env:CANEY_DESKTOP_NO_TRAY = '1'
$all = New-Object Collections.ArrayList
function Start-One([string]$words) {
    $id = [CaneyDesktop]::Start($App, "`"$App`" $words", $name, $PSScriptRoot)
    $process = Get-Process -Id $id
    $null = $process.Handle
    $null = $all.Add($process)
    return $process
}
function Wait-Until([int]$seconds, [scriptblock]$held) {
    $end = (Get-Date).AddSeconds($seconds)
    while (-not (& $held)) { if ((Get-Date) -gt $end) { return $false }; Start-Sleep -Milliseconds 30 }
    return $true
}
$folder = Join-Path $env:TEMP "caney-desktop-one-$PID"
try {
    for ($round = 1; $round -le $Rounds; $round++) {
        $env:CANEY_DESKTOP_TRAY = Join-Path $folder "round-$round"
        New-Item -ItemType Directory $env:CANEY_DESKTOP_TRAY | Out-Null
        $log = Join-Path $env:CANEY_DESKTOP_TRAY 'tray.txt'
        function Lines([string]$want) { return @(Get-Content $log -ErrorAction SilentlyContinue | Where-Object { $_ -match $want }) }
        $these = 1..$Starts | ForEach-Object { Start-One "--background number$_ `"two words`"" }
        $null = Wait-Until 60 { @($these | Where-Object { -not $_.HasExited }).Count -le 1 }
        $left = @($these | Where-Object { -not $_.HasExited })
        Check "$round of $Starts starts at once one goes on" ($left.Count -eq 1 -and (Lines '^first ').Count -eq 1)
        # Windows does not give every exit code of a process that ends soon after its start; each also wrote down what it was told.
        $told = @($these | Where-Object { $_.HasExited -and $_.ExitCode -in 7, $null -and (Get-Content (Join-Path $env:CANEY_DESKTOP_TRAY "second-$($_.Id).txt") -ErrorAction SilentlyContinue) -eq 'handed over' })
        Check "$round every other is handed over, with its words" ($told.Count -eq $Starts - 1 -and (Lines '^start --background\|number\d+\|two words in ').Count -eq $Starts - 1)
        $null = Start-One 'quit slow'
        # A busy computer takes long to start one, and the next would come before it.
        $null = Wait-Until 60 { (Lines '^last work$').Count -eq 1 }
        $next = Start-One '--background after'
        $null = Wait-Until 20 { (Lines '^first ').Count -eq 2 }
        $lines = @(Get-Content $log)
        Check "$round a start while the first quits is the next first, once that is done" ((Lines "^first $($next.Id)$").Count -eq 1 -and [array]::IndexOf($lines, "first $($next.Id)") -gt [array]::IndexOf($lines, 'last work done'))
        Check "$round the one that quit ended with exit code 0" ($left[0].WaitForExit(5000) -and $left[0].ExitCode -eq 0)
        $null = Wait-Until 20 { (Lines '^ready$').Count -eq 2 }
        if (-not $next.HasExited) { $next.Kill(); $null = $next.WaitForExit(5000) }
        $third = Start-One '--background third'
        Check "$round after a kill the next start is first" (Wait-Until 20 { (Lines "^first $($third.Id)$").Count -eq 1 -and (Lines '^ready$').Count -eq 3 })
        if ($third.HasExited) { break }
        $null = [Halt]::NtSuspendProcess($third.Handle)
        $late = Start-One 'late'
        # Half a minute from its own start, since one that only starts may be silent too.
        Check "$round one that hangs is said to" ($late.WaitForExit(50000) -and $late.ExitCode -eq 8 -and (Get-Content (Join-Path $env:CANEY_DESKTOP_TRAY "second-$($late.Id).txt")) -eq 'hung')
        $null = [Halt]::NtResumeProcess($third.Handle)
        $end = Start-One 'quit'
        Check "$round and answers again as it goes on" ($end.WaitForExit(20000) -and $end.ExitCode -eq 7 -and $third.WaitForExit(20000) -and $third.ExitCode -eq 0)
        if ($script:failed -gt 0) { break }
    }
    if ($script:failed -eq 0) {
        $env:CANEY_DESKTOP_TRAY = Join-Path $folder 'fewer'
        New-Item -ItemType Directory $env:CANEY_DESKTOP_TRAY | Out-Null
        $log = Join-Path $env:CANEY_DESKTOP_TRAY 'tray.txt'
        function Names { return @([IO.Directory]::GetFiles('\\.\pipe\') | Where-Object { $_ -like '*caney-S-1-*' }) }
        $before = Names
        $first = Start-One '--background'
        $null = Wait-Until 60 { (Lines '^ready$').Count -eq 1 }
        $pipe = @(Names | Where-Object { $before -notcontains $_ })
        $low = Join-Path $folder 'low'
        New-Item -ItemType Directory $low | Out-Null
        # A program without a window or a console. It asks for the pipe of the one that is there, to read, to write and for both, and writes down
        # Windows' answers; without `asks` it makes the pipe, and writes down how many bytes came.
        Add-Type -OutputType WindowsApplication -OutputAssembly "$low\holds.exe" -TypeDefinition @'
using System; using System.IO; using System.IO.Pipes; using System.Runtime.InteropServices;
static class Holds {
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateFile(string name, uint access, uint share, IntPtr security, uint how, uint flags, IntPtr template);
    static int Main(string[] args) {
        try {
            if (args.Length > 2) {
                string said = "";
                foreach (uint access in new uint[] { 0x80000000, 0x40000000, 0xC0000000 }) {
                    IntPtr there = CreateFile("\\\\.\\pipe\\" + args[0], access, 0, IntPtr.Zero, 3, 0, IntPtr.Zero);
                    said += (there == new IntPtr(-1) ? Marshal.GetLastWin32Error() : 0) + " ";
                }
                File.WriteAllText(args[1] + "\\asked.txt", said.Trim());
                return 0;
            }
            var pipe = new NamedPipeServerStream(args[0], PipeDirection.InOut, 4, PipeTransmissionMode.Message, PipeOptions.Asynchronous);
            File.WriteAllText(args[1] + "\\there.txt", "");
            for (int count = 0; ; ) {
                try { pipe.WaitForConnection(); int got; while ((got = pipe.Read(new byte[4096], 0, 4096)) > 0) { count += got; } } catch (IOException) { }
                File.WriteAllText(args[1] + "\\came.txt", count.ToString());
                try { pipe.Disconnect(); } catch (IOException) { } catch (InvalidOperationException) { }
            }
        } catch (Exception error) { File.WriteAllText(args[1] + "\\error.txt", error.ToString()); return 1; }
    }
}
'@
        $null = & icacls $low /setintegritylevel '(OI)(CI)low'
        $null = & icacls "$low\holds.exe" /setintegritylevel low
        $how = New-Object Diagnostics.ProcessStartInfo "$low\holds.exe", "$("$pipe".Substring(9)) `"$low`" asks"
        $how.UseShellExecute = $false
        $asks = [Diagnostics.Process]::Start($how)
        $null = $all.Add($asks)
        $null = $asks.WaitForExit(20000)
        $asked = Get-Content "$low\asked.txt" -ErrorAction SilentlyContinue
        # ERROR_ACCESS_DENIED, three times.
        Check "one of fewer rights opens the pipe for nothing: $asked" ($asked -eq '5 5 5')
        $quit = Start-One 'quit'
        Check 'and a start is handed over beside it' ($quit.WaitForExit(20000) -and $quit.ExitCode -eq 7 -and $first.WaitForExit(20000))
        $how.Arguments = "$("$pipe".Substring(9)) `"$low`""
        $holds = [Diagnostics.Process]::Start($how)
        $null = $all.Add($holds)
        $there = Wait-Until 20 { Test-Path "$low\there.txt" }
        if (Test-Path "$low\error.txt") { Get-Content "$low\error.txt" }
        Check 'one of fewer rights has the name' ($pipe.Count -eq 1 -and $there -and @(Names) -contains $pipe[0])
        $late = Start-One '--background late'
        Check 'it is said to have other rights, and that start is no second first' ($late.WaitForExit(20000) -and $late.ExitCode -eq 8 -and (Get-Content (Join-Path $env:CANEY_DESKTOP_TRAY "second-$($late.Id).txt")) -eq 'otherRights')
        Check "nothing was sent to it: $(Get-Content "$low\came.txt" -ErrorAction SilentlyContinue) bytes" ((Wait-Until 10 { Test-Path "$low\came.txt" }) -and (Get-Content "$low\came.txt") -eq '0')
    }
} finally {
    if ($script:failed -gt 0) {
        "exit codes: $(($all | ForEach-Object { if ($_.HasExited) { $_.ExitCode } else { 'runs' } }) -join ' ')"
        Get-Content $log -ErrorAction SilentlyContinue
        Get-ChildItem (Join-Path $env:CANEY_DESKTOP_TRAY 'times-*.txt') | ForEach-Object { $file = $_.BaseName; Get-Content $_.FullName | ForEach-Object { "$_  ($file)" } } | Sort-Object
    }
    foreach ($process in $all) { if (-not $process.HasExited) { $process.Kill() } }
    $null = [CaneyDesktop]::CloseDesktop($desktop)
    if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
}
if ($script:failed -eq 0) { 'PASSED' } else { 'FAILED'; exit 1 }
