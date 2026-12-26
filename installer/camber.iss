; Setup for Camber on Windows: Camber.exe and the Camber Camera source, Camber.Camera.dll.
; Build it with installer/package.ps1. It keeps the identity of the first (C#) Setup, so it
; upgrades an installed copy of that build in place and removes its program files.
#define AppName "Camber Camera"
#ifndef AppVersion
  #error Pass AppVersion from installer/package.ps1; Cargo.toml is the version source.
#endif
#ifndef PublishDirectory
  #define PublishDirectory "..\target\dist\invalid-build-path"
#endif
#if !FileExists(PublishDirectory + "\Camber.exe")
  #error Camber.exe is missing. Build Setup with installer/package.ps1.
#endif
#if !FileExists(PublishDirectory + "\Camber.Camera.dll")
  #error Camber.Camera.dll is missing. Build the native camera source before building Setup.
#endif
[Setup]
AppId={{CC6E4C7C-9D73-44C2-B7F1-B64162890CF6}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Camber
AppComments=Your phone. A better camera.
DefaultDirName={autopf}\Camber
DefaultGroupName=Camber
DisableProgramGroupPage=yes
DisableWelcomePage=no
DisableDirPage=no
UsePreviousAppDir=yes
UsePreviousTasks=yes
WizardStyle=modern dynamic
WizardSizePercent=110
; Pictures for each screen scaling, drawn by brand/source/make_kit.py. The same ones suit the dark wizard.
#define SidePictures "images\wizard-202.png,images\wizard-269.png,images\wizard-336.png,images\wizard-430.png,images\wizard-534.png"
#define SmallPictures "images\wizard-small-58.png,images\wizard-small-77.png,images\wizard-small-97.png,images\wizard-small-124.png,images\wizard-small-159.png"
WizardImageFile={#SidePictures}
WizardImageFileDynamicDark={#SidePictures}
WizardSmallImageFile={#SmallPictures}
WizardSmallImageFileDynamicDark={#SmallPictures}
SetupIconFile=..\crates\camber-app\assets\camber.ico
ShowLanguageDialog=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
PrivilegesRequired=admin
OutputDir=..\target\dist\release
OutputBaseFilename=Camber-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
LZMANumBlockThreads=2
UninstallDisplayIcon={app}\Camber.exe
CloseApplications=no
[Messages]
WelcomeLabel1=Welcome to Camber
WelcomeLabel2=Your phone. A better camera.%n%nSet up your Android phone as a camera for Discord, Google Meet, Teams, Zoom and more.%n%nSetup installs Camber for all Windows users. You choose the location and optional shortcuts on the next pages.%n%nYour camera stays off until you approve sharing on your phone. Your existing microphone stays selected.
SelectDirDesc=Where should Camber be installed?
SelectDirLabel3=Choose a folder for Camber. Your settings and paired devices are stored separately and are preserved when updating.
SelectTasksDesc=Make Camber work your way
SelectTasksLabel2=Choose the optional shortcuts below. These choices apply to all Windows users on this PC. Startup opens Camber in the tray; it never starts camera sharing.
ReadyLabel1=Ready to set up your camera
FinishedHeadingLabel=Camber is ready
FinishedLabel=Open Camber, install the Android companion, then scan the QR code to pair.%n%nKeep both devices on the same trusted Wi-Fi network. In your meeting app, select Camber Camera and keep your existing microphone.
[Files]
; Setup runs this copy before installing anything to find running Camber sessions.
Source: "{#PublishDirectory}\Camber.exe"; DestDir: "{tmp}"; Flags: dontcopy
; uninsrestartdelete: Windows' camera service may still hold the camera DLL when Camber is removed.
Source: "{#PublishDirectory}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs uninsrestartdelete
#define CamberExecutable "Camber.exe"
#define CamberStartupArguments "--background"
#include "options.iss"
[InstallDelete]
; Earlier 0.10 builds of Setup copied the repository's documents in. README.txt, LICENSE.txt and
; THIRD-PARTY-LICENSES.txt replace them; the folders go only if nothing else is left in them.
Type: files; Name: "{app}\README.md"
Type: files; Name: "{app}\PRIVACY.md"
Type: files; Name: "{app}\USER-GUIDE.md"
Type: files; Name: "{app}\docs\*.md"
Type: files; Name: "{app}\docs\requirements.csv"
Type: files; Name: "{app}\docs\beta-evidence.template.json"
Type: files; Name: "{app}\docs\history\pre-0.9\*.md"
Type: files; Name: "{app}\licenses\DirectXTK-MIT.txt"
Type: files; Name: "{app}\licenses\MediaPipe-Apache-2.0.txt"
Type: files; Name: "{app}\licenses\NOTICE.md"
Type: files; Name: "{app}\licenses\Rust-crates.txt"
Type: files; Name: "{app}\licenses\Rust-standard-library.html"
Type: files; Name: "{app}\licenses\Slint-Royalty-free-2.0.md"
Type: dirifempty; Name: "{app}\docs\history\pre-0.9"
Type: dirifempty; Name: "{app}\docs\history"
Type: dirifempty; Name: "{app}\docs"
Type: dirifempty; Name: "{app}\licenses"
[UninstallDelete]
; Copies of the camera DLL that an upgrade moved aside while Windows held them (see [Code]).
Type: files; Name: "{app}\Camber.Camera.dll.*.old"
[Icons]
Name: "{group}\Camber Camera"; Filename: "{app}\Camber.exe"
[Run]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Camber local signaling"""; Flags: runhidden waituntilterminated
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Camber local video"""; Flags: runhidden waituntilterminated
Filename: "{sys}\regsvr32.exe"; Parameters: "/s ""{app}\Camber.Camera.dll"""; Flags: runhidden waituntilterminated
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""Camber local signaling"" dir=in action=allow program=""{app}\Camber.exe"" protocol=TCP localport=47771 profile=private remoteip=localsubnet"; Flags: runhidden waituntilterminated
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""Camber local video"" dir=in action=allow program=""{app}\Camber.exe"" protocol=UDP profile=private remoteip=localsubnet"; Flags: runhidden waituntilterminated
Filename: "{app}\Camber.exe"; Description: "Open Camber"; WorkingDir: "{app}"; Flags: postinstall nowait skipifsilent runasoriginaluser
[UninstallRun]
; Run IDs differ from the C# build's, whose entries stay in an upgraded uninstall log and now find
; their files gone. The firewall entries are identical in both, so they share IDs.
Filename: "{app}\Camber.exe"; Parameters: "--remove-camera"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveCameraRegistration"
Filename: "{sys}\regsvr32.exe"; Parameters: "/s /u ""{app}\Camber.Camera.dll"""; Flags: runhidden waituntilterminated; RunOnceId: "UnregisterCameraSource"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Camber local signaling"""; Flags: runhidden waituntilterminated; RunOnceId: "RemoveSignalingRule"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Camber local video"""; Flags: runhidden waituntilterminated; RunOnceId: "RemoveVideoRule"
[Code]
#include "legacy-cleanup.iss"

// Asks this account's Camber to quit (it declines while a camera session is active), then checks
// every Windows account for Camber or the earlier C# build. Fails closed.
function CamberClosed(const Camber: String): Boolean;
var Code: Integer;
begin
  Result := False;
  if not Exec(Camber, '--shutdown', '', SW_HIDE, ewWaitUntilTerminated, Code) then exit;
  Result := Exec(Camber, '--check-running', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  ExtractTemporaryFile('Camber.exe');
  if not CamberClosed(ExpandConstant('{tmp}\Camber.exe')) then
    Result := 'Camber is sharing a camera or is open on another Windows account. Stop sharing and quit Camber on every account, then run Setup again. Setup never interrupts an active camera session.';
end;

const MOVEFILE_DELAY_UNTIL_REBOOT = 4;
// NewName is passed as 0 (NULL), which asks Windows to delete the file instead of moving it.
function MoveFileExToNothing(Existing: String; NewName: Cardinal; Flags: Cardinal): Boolean;
  external 'MoveFileExW@kernel32.dll stdcall';

// Deletes a folder now, or whatever of it Windows will not let go of at the next restart. Windows'
// camera service can keep the C# build's camera DLL loaded after its registration has moved to the
// new one. Files first, then the folders, which are empty by then.
procedure RemoveAtRestart(const Folder: String);
var Entry: TFindRec; Path: String;
begin
  if FindFirst(Folder + '\*', Entry) then begin
    try
      repeat
        Path := Folder + '\' + Entry.Name;
        if (Entry.Name <> '.') and (Entry.Name <> '..') then begin
          if (Entry.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then RemoveAtRestart(Path)
          else if not DeleteFile(Path) then MoveFileExToNothing(Path, 0, MOVEFILE_DELAY_UNTIL_REBOOT);
        end;
      until not FindNext(Entry);
    finally
      FindClose(Entry);
    end;
  end;
  if not RemoveDir(Folder) then MoveFileExToNothing(Folder, 0, MOVEFILE_DELAY_UNTIL_REBOOT);
end;

// True when Folder holds exactly one entry, the file Name.
function HoldsOnly(const Folder, Name: String): Boolean;
var Entry: TFindRec; Count: Integer; Other: Boolean;
begin
  Count := 0;
  Other := False;
  if FindFirst(Folder + '\*', Entry) then begin
    try
      repeat
        if (Entry.Name <> '.') and (Entry.Name <> '..') then begin
          Count := Count + 1;
          if ((Entry.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0) or (CompareText(Entry.Name, Name) <> 0) then Other := True;
        end;
      until not FindNext(Entry);
    finally
      FindClose(Entry);
    end;
  end;
  Result := (Count = 1) and not Other;
end;

// The C# build kept its program in {app}\app behind a launcher, {app}\Camber.Desktop.exe.
// Remove it only when that build's own files are there, so an unrelated folder is never touched.
procedure RemoveCSharpBuild;
var Folder: String;
begin
  Folder := ExpandConstant('{app}\app');
  if FileExists(Folder + '\Camber.Desktop.dll') and FileExists(Folder + '\Camber.Host.exe') then begin
    DelTree(Folder, True, True, True);
    DeleteFile(ExpandConstant('{app}\Camber.Desktop.exe'));
    if DirExists(Folder) then RemoveAtRestart(Folder);
  end
  // Setup 0.10.0-dev.1 could leave the folder holding only the camera DLL that Windows had loaded.
  else if HoldsOnly(Folder, 'Camber.Camera.dll') then RemoveAtRestart(Folder);
end;

// Windows' camera service can hold Camber.Camera.dll for a while after Camber quits, and a loaded
// DLL cannot be replaced or deleted. It can be renamed, though: the service keeps using the old
// copy under its new name, the new one goes in under the real name, and Windows deletes the old
// copy at the next restart. Older moved copies that nothing holds any more are deleted now.
procedure MoveAsideLoadedCamera;
var Dll, Moved: String; Entry: TFindRec;
begin
  if FindFirst(ExpandConstant('{app}\Camber.Camera.dll.*.old'), Entry) then begin
    try
      repeat
        DeleteFile(ExpandConstant('{app}\') + Entry.Name);
      until not FindNext(Entry);
    finally
      FindClose(Entry);
    end;
  end;
  Dll := ExpandConstant('{app}\Camber.Camera.dll');
  if FileExists(Dll) and not DeleteFile(Dll) then begin
    Moved := Dll + '.' + GetDateTimeString('yyyymmddhhnnss', #0, #0) + '.old';
    if RenameFile(Dll, Moved) then MoveFileExToNothing(Moved, 0, MOVEFILE_DELAY_UNTIL_REBOOT)
    else Log('Camber.Camera.dll is in use and could not be moved aside.');
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  // Before files are copied, so a new file that matches an old one is never removed.
  if CurStep = ssInstall then begin
    RemoveKnownLegacyFiles;
    RemoveEmptyLegacyFolders;
    RemoveCSharpBuild;
    MoveAsideLoadedCamera;
  end;
end;

// SuppressibleMsgBox, because a silent uninstall (/SUPPRESSMSGBOXES) must end with its refusal
// instead of waiting on a message nobody sees, as it would under SYSTEM or a deployment tool.
function InitializeUninstall(): Boolean;
var Camber: String;
begin
  Result := False;
  Camber := ExpandConstant('{app}\Camber.exe');
  if not FileExists(Camber) then begin
    SuppressibleMsgBox('Camber cannot verify running sessions. Close Camber on all accounts and repair this installation before uninstalling.', mbError, MB_OK, IDOK);
    exit;
  end;
  if not CamberClosed(Camber) then begin
    SuppressibleMsgBox('Stop sharing and quit Camber on all Windows accounts before uninstalling. Uninstall never interrupts an active camera session.', mbInformation, MB_OK, IDOK);
    exit;
  end;
  Result := True;
end;
