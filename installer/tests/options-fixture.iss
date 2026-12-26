; Exercises the exact production task/link entries with no elevation, COM,
; firewall, real startup entries, user settings or camera activity.
; installer/tests/test-options.ps1 compiles and runs it.
#define CamberDesktopFolder "{app}\test-desktop"
#define CamberStartupFolder "{app}\test-startup"
; Any small executable stands in for the app; the fixture never runs it.
#ifndef FixtureProgram
  #define FixtureProgram "..\..\native\build\Camber.ImageTests.exe"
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
#include "..\options.iss"
[Files]
Source: "{#FixtureProgram}"; DestDir: "{app}"; DestName: "{#CamberExecutable}"; Flags: ignoreversion
