$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
Push-Location "$ScriptDir\src-tauri"

Write-Host "Compiling J.A.R.V.I.S. Mark VII (Rust + Tauri v2 Windows Release)..." -ForegroundColor Cyan
cargo build --release

$BuiltExe = "$ScriptDir\src-tauri\target\release\jarvis-hud.exe"
$OutExe = "$ScriptDir\J.A.R.V.I.S.-Windows-x64.exe"
Copy-Item -Path $BuiltExe -Destination $OutExe -Force

Pop-Location
Write-Host "Build complete! Double-click J.A.R.V.I.S.-Windows-x64.exe or launch_jarvis_windows.bat to start." -ForegroundColor Green
