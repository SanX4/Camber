; Exercises the exact production task/link entries with no elevation, COM,
; firewall, real startup entries, user settings or camera activity.
; tools/test-installer-options.ps1 compiles it once per layout: the C# build
; (Camber.Desktop.exe --startup) and the Rust build (Camber.exe --background).
#define CamberDesktopFolder "{app}\test-desktop"
#define CamberStartupFolder "{app}\test-startup"
#ifndef CamberExecutable
  #define CamberExecutable "Camber.Desktop.exe"
#endif
; Any small executable stands in for the app; the fixture never runs it.
#ifndef FixtureProgram
  #define FixtureProgram "..\..\native\build-msvc-local\Camber.Launcher.exe"
#endif
[Setup]
AppId=Camber-Installer-Options-Fixture
AppName=Camber installer options fixture
AppVersion=1.0
DefaultDirName={localappdata}\Camber-Installer-Options-Fixture
PrivilegesRequired=lowest
CreateUninstallRegKey=no
DisableProgramGroupPage=yes
DisableDirPage=no
WizardStyle=modern dynamic
OutputBaseFilename=Camber-Installer-Options-Fixture
UsePreviousTasks=yes
Uninstallable=yes
CloseApplications=no
[Files]
Source: "{#FixtureProgram}"; DestDir: "{app}"; DestName: "{#CamberExecutable}"; Flags: ignoreversion
#include "..\options.iss"
