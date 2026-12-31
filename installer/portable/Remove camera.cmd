@echo off
rem Removes Camber Camera from Windows. Run it before you delete this folder. Needs administrator rights.
net session >nul 2>&1
if errorlevel 1 (
  powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
  exit /b
)
"%SystemRoot%\System32\regsvr32.exe" /s /u "%~dp0Camber.Camera.dll"
echo Camber Camera is removed. You can now delete this folder.
pause
