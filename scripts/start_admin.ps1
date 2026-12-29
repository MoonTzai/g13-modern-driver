# Launch Logitech G13 Modern Daemon with Administrator privileges
# (Required by Windows UIPI so SendInput WASD/keys work inside elevated games like Sky: CotL)
Start-Process -FilePath "$PSScriptRoot\..\target\release\g13-daemon.exe" -WorkingDirectory "$PSScriptRoot\.." -Verb RunAs
