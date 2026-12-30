@echo off
chcp 65001 >nul
setlocal
net session >nul 2>&1
if %errorlevel% neq 0 (
  powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
  exit /b
)

for %%I in ("%~dp0..\target\release\LogitechLed.dll") do set "PROXY_DLL=%%~fI"
if not exist "%PROXY_DLL%" (
  echo [错误] 未找到代理库: %PROXY_DLL%
  pause
  exit /b 1
)

set "REG_KEY=HKLM\SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary"
reg add "%REG_KEY%" /ve /t REG_SZ /d "%PROXY_DLL%" /f
echo.
echo [完成] 已启用 Logitech LED SDK 透明双发代理:
echo   %PROXY_DLL%
echo.
echo 原厂 LGS 灯光特效 100%% 保留，同时所有支持罗技 LED SDK 的游戏（含文明 6）都会同步驱动 G13 变色！
echo 如需还原，请双击同目录下的「还原原厂灯光SDK(管理员).bat」。
pause
