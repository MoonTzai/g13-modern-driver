$ErrorActionPreference = "Stop"
$origDll = "C:\Program Files\Logitech Gaming Software\SDK\LED\x64\LogitechLed.dll"
$key = "HKLM\SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary"
& reg.exe add $key /ve /t REG_SZ /d $origDll /f
if ($LASTEXITCODE -ne 0) {
    Write-Host "[ERROR] reg add failed with exit code $LASTEXITCODE" -ForegroundColor Red
    Read-Host "Press Enter to exit"
    exit $LASTEXITCODE
}

$regPath = "Registry::HKEY_LOCAL_MACHINE\SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary"
$val = (Get-ItemProperty -LiteralPath $regPath -Name "(default)")."(default)"

Write-Host ""
Write-Host "[OK] Restored original Logitech Gaming Software LED SDK!" -ForegroundColor Green
Write-Host "  ServerBinary = $val"
Write-Host ""
Read-Host "Press Enter to close"
