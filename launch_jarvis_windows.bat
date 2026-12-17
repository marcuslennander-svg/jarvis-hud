@echo off
title J.A.R.V.I.S. Mark VII Launcher
set "DIR=%~dp0"

if exist "%DIR%J.A.R.V.I.S.-Windows-x64.exe" (
    start "" "%DIR%J.A.R.V.I.S.-Windows-x64.exe"
    exit /b 0
)

if exist "%DIR%dist\windows\J.A.R.V.I.S.-Windows-x64.exe" (
    start "" "%DIR%dist\windows\J.A.R.V.I.S.-Windows-x64.exe"
    exit /b 0
)

if exist "%DIR%src-tauri\target\release\jarvis-hud.exe" (
    start "" "%DIR%src-tauri\target\release\jarvis-hud.exe"
    exit /b 0
)

echo Building J.A.R.V.I.S. Mark VII for Windows...
powershell -ExecutionPolicy Bypass -File "%DIR%build_jarvis_windows.ps1"
if exist "%DIR%J.A.R.V.I.S.-Windows-x64.exe" (
    start "" "%DIR%J.A.R.V.I.S.-Windows-x64.exe"
)
