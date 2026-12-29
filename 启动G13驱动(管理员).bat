@echo off
cd /d "%~dp0"
if exist "%~dp0target_next\release\g13-daemon.exe" (
    copy /Y "%~dp0target_next\release\g13-daemon.exe" "%~dp0target\release\g13-daemon.exe" >nul 2>&1
    if not errorlevel 1 del /Q "%~dp0target_next\release\g13-daemon.exe" >nul 2>&1
)
powershell -NoProfile -WindowStyle Hidden -Command "Start-Process -FilePath '%~dp0target\release\g13-daemon.exe' -WorkingDirectory '%~dp0' -Verb RunAs"
