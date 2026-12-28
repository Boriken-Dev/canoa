# For the scripts beside it: `. "$PSScriptRoot\built_app.ps1"` after their `param`. Where no -App was given, $App becomes the test app built
# last here, for arm64 or x64; with neither the script ends with exit code 2.
if (-not $App) {
    $App = Get-ChildItem "$PSScriptRoot\app\build\windows\*\runner\Release\caney_desktop_test.exe" -ErrorAction Ignore |
        Sort-Object LastWriteTime | Select-Object -Last 1 -ExpandProperty FullName
}
if (-not $App -or -not (Test-Path -LiteralPath $App)) {
    Write-Output 'could not run: build the test app first (flutter build windows in tool\desktop_test\app, with windowing on), or name one with -App'
    exit 2
}
