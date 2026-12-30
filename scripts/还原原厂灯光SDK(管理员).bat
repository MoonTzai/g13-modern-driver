@echo off
cd /d "%~dp0"
set "PS_SCRIPT=%~dp0restore_led_sdk.ps1"
powershell -NoProfile -Command "$p = $env:PS_SCRIPT; Start-Process powershell.exe -Verb RunAs -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File',('\"' + $p + '\"'))"
