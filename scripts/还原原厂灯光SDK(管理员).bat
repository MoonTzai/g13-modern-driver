@echo off
chcp 65001 >nul
setlocal
net session >nul 2>&1
if %errorlevel% neq 0 (
  powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
  exit /b
)

set "ORIG_DLL=C:\Program Files\Logitech Gaming Software\SDK\LED\x64\LogitechLed.dll"
set "REG_KEY=HKLM\SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary"
reg add "%REG_KEY%" /ve /t REG_SZ /d "%ORIG_DLL%" /f
echo.
echo [完成] 已还原为原厂 Logitech Gaming Software LED SDK:
echo   %ORIG_DLL%
pause
