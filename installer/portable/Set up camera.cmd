@echo off
rem Registers Camber Camera with Windows so meeting apps can see it. Needs administrator rights once.
net session >nul 2>&1
if errorlevel 1 (
  powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
  exit /b
)
"%SystemRoot%\System32\regsvr32.exe" /s "%~dp0Camber.Camera.dll"
if errorlevel 1 (echo Camber Camera could not be set up. & pause & exit /b 1)
echo Camber Camera is set up. Open Camber.exe and pick Camber Camera in your meeting app.
pause
