$ErrorActionPreference = "Stop"
$proxyDll = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\target\release\LogitechLed.dll"))
if (-not (Test-Path $proxyDll)) {
    Write-Host "[ERROR] LogitechLed.dll not found: $proxyDll" -ForegroundColor Red
    Read-Host "Press Enter to exit"
    exit 1
}

$key = "HKLM\SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary"
& reg.exe add $key /ve /t REG_SZ /d $proxyDll /f
if ($LASTEXITCODE -ne 0) {
    Write-Host "[ERROR] reg add failed with exit code $LASTEXITCODE" -ForegroundColor Red
    Read-Host "Press Enter to exit"
    exit $LASTEXITCODE
}

$regPath = "Registry::HKEY_LOCAL_MACHINE\SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary"
$val = (Get-ItemProperty -LiteralPath $regPath -Name "(default)")."(default)"

Write-Host ""
Write-Host "[OK] LogitechLed.dll dual-forward proxy enabled!" -ForegroundColor Green
Write-Host "  ServerBinary = $val"
Write-Host ""
Write-Host "Original LGS RGB effects are preserved; Civ VI and all Logitech LED SDK games will now sync G13 RGB live."
Write-Host ""
Read-Host "Press Enter to close"
