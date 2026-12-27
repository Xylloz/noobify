; The installer for noobify, built by package.sh with Inno Setup 6:
;   ISCC /DAppVersion=0.1.1 [/DAppNumber=0.1.1] /DSourceDir=<the packaged folder> /DIconFile=<noobify.ico> /DOutputName=<file name> installer.iss
; It installs for the current user only, so it never asks for administrator rights, and
; noobify can keep the yt-dlp in its own tools folder up to date.

#define AppName "noobify"
#define AppExe "noobify.exe"
#define Publisher "xylloz"
; Windows' version numbers are numbers only: an experimental version (0.5.0-beta.1)
; passes its numbers (0.5.0) as AppNumber.
#ifndef AppNumber
  #define AppNumber AppVersion
#endif

[Setup]
; (A .noobify file opens here: Explorer is told when setup ends.)
ChangesAssociations=yes
; Identifies noobify to Windows across versions: a newer installer upgrades in place.
AppId={{6B1F4C0E-52A7-4E0B-9C3D-7E1A0D5B8F42}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#Publisher}
AppCopyright=Copyright (c) 2026 {#Publisher}
; What Explorer shows for the setup program itself.
VersionInfoVersion={#AppNumber}
VersionInfoProductVersion={#AppNumber}
VersionInfoProductTextVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoCompany={#Publisher}
VersionInfoDescription={#AppName} setup
VersionInfoCopyright=Copyright (c) 2026 {#Publisher}
DefaultDirName={localappdata}\Programs\{#AppName}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
; The pages: a welcome, where to install it, the shortcuts and links it sets up, a
; summary to check, then the finish page that opens noobify. Every choice starts at
; what most people want, so Next all the way through is right, and anyone who wants
; it elsewhere or without a shortcut can say so. No licence to accept: the GPL asks
; nothing of someone who only runs it (the licences are in LICENSES.txt).
DisableWelcomePage=no
; The folder is asked the first time; an update goes where noobify already is.
DisableDirPage=auto
DisableReadyPage=no
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExe}
SetupIconFile={#IconFile}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=dist
OutputBaseFilename={#OutputName}
; A noobify running from this folder, and any yt-dlp or ffmpeg it left working, is
; found by the files it holds open and closed before they are replaced: the wizard
; offers to, a silent run just does. (AppMutex would only ask for it to be closed,
; give up at once when silent, and count a portable noobify running from elsewhere.)
CloseApplications=yes
; Setup starts noobify itself afterwards, see [Run].
RestartApplications=no

[Messages]
WelcomeLabel1=Welcome to noobify
WelcomeLabel2=This installs noobify {#AppVersion}, a free music player that puts Spotify, YouTube and SoundCloud in one place: one library, one queue, one search.%n%nIt installs for your Windows user only, so it never asks for administrator rights, and it keeps itself up to date from then on.
WizardSelectTasks=Desktop shortcut
SelectTasksDesc=noobify goes in the Start menu. It can go on your desktop too.
SelectTasksLabel2=Untick it if you don't want one, then click Next.
FinishedHeadingLabel=noobify is installed
FinishedLabel=noobify is ready. Find it in the Start menu (and on your desktop, if you chose that).%n%nIt keeps itself up to date, and your settings, history and saved songs stay when it does.

[Tasks]
; Ticked: what most people want. The Start menu entry and noobify:// links (the
; Discord buttons and listen-along) always go in, as before. (An update keeps what was chosen last time.)
Name: "desktopicon"; Description: "Put a shortcut on the desktop"; GroupDescription: "Shortcuts:"

[Files]
; README.txt is about the zip (unzip, then run), so it stays out.
Source: "{#SourceDir}\*"; DestDir: "{app}"; Excludes: "README.txt"; Flags: recursesubdirs ignoreversion

[InstallDelete]
; What marked the earlier YouTube-only and Spotify copies; there is one edition now.
Type: files; Name: "{app}\youtube-only"
Type: files; Name: "{app}\client-id.txt"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; noobify:// links (the "Play on noobify" page on a friend's Discord status) open
; the installed noobify, which plays the song.
Root: HKCU; Subkey: "Software\Classes\noobify"; ValueType: string; ValueData: "URL:noobify"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\noobify"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\noobify\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe}"
Root: HKCU; Subkey: "Software\Classes\noobify\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" --open ""%1"""
; A playlist a friend sent as one file (.noobify): a double-click opens it in noobify.
Root: HKCU; Subkey: "Software\Classes\.noobify"; ValueType: string; ValueData: "noobify.playlist"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\noobify.playlist"; ValueType: string; ValueData: "noobify playlist"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\noobify.playlist\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe}"
Root: HKCU; Subkey: "Software\Classes\noobify.playlist\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" --open ""%1"""

[Run]
; The checkbox on the wizard's last page.
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; An update: noobify closed itself and ran this setup silently with /RELAUNCH (see
; finish in src/update.rs), so setup brings it back, started the way it was before.
Filename: "{app}\{#AppExe}"; Parameters: "{param:RELAUNCHARGS}"; Flags: nowait skipifnotsilent; Check: Relaunch

[UninstallDelete]
; yt-dlp replaces itself here when it updates, leaving files setup did not install.
Type: filesandordirs; Name: "{app}\tools"
; Updates noobify downloaded for itself, and the folder if that was all it held.
Type: filesandordirs; Name: "{localappdata}\{#AppName}\updates"
Type: dirifempty; Name: "{localappdata}\{#AppName}"

[Code]
var
  { Whether the person uninstalling also wants their settings gone. }
  DeleteSettings: Boolean;

{ Whether setup was run with /RELAUNCH. }
function Relaunch(): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/RELAUNCH') = 0 then
      Result := True;
end;

{ Whether this run installed everything (an update that stops short of it puts
  the noobify it closed back as it was, below). }
var
  Installed: Boolean;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    Installed := True;
end;

{ An update noobify started (/RELAUNCH) that failed, or was stopped, opens the
  noobify it closed again, so it can be used as before; noobify then says the update
  didn't install and how to install it by hand. }
procedure DeinitializeSetup();
var
  Exe: String;
  Code: Integer;
begin
  if Installed or not Relaunch() then
    Exit;
  try
    Exe := ExpandConstant('{app}\{#AppExe}');
    if FileExists(Exe) then
      Exec(Exe, ExpandConstant('{param:RELAUNCHARGS}'), '', SW_SHOW, ewNoWait, Code);
  except
  end;
end;

{ Whether the installed noobify is running: Windows lets nobody write to the file
  of a running program. }
function Running(): Boolean;
var
  Exe: String;
  Stream: TFileStream;
begin
  Result := False;
  Exe := ExpandConstant('{app}\{#AppExe}');
  if not FileExists(Exe) then
    Exit;
  try
    Stream := TFileStream.Create(Exe, fmOpenReadWrite or fmShareExclusive);
    Stream.Free;
  except
    Result := True;
  end;
end;

{ Whether any noobify is open: the installed one, or a copy run from anywhere else
  (a portable folder, say). }
function NoobifyOpen(): Boolean;
var
  Code: Integer;
begin
  { Every program by its whole path, and started in Windows' own folder: by a name
    alone it is looked for along the PATH, and what comes first there is run. }
  Result := Exec(ExpandConstant('{sys}\cmd.exe'), ExpandConstant('/D /S /C ""{sys}\tasklist.exe" /FI "IMAGENAME eq {#AppExe}" /NH | "{sys}\find.exe" /I "{#AppExe}""'), ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

{ Waits up to five seconds for every noobify to have closed. }
function AllClosed(): Boolean;
var
  I: Integer;
begin
  for I := 1 to 20 do
  begin
    Result := not NoobifyOpen();
    if Result then
      Exit;
    Sleep(250);
  end;
end;

{ Installing by hand, every noobify that is open is closed first, after one OK:
  Windows won't replace a program that is running, and a copy left open elsewhere
  would answer when the new one starts, in its place (one noobify runs at a time).
  The last page then offers to open the new version. (An update noobify makes runs
  silently and closes the installed noobify itself.) }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  if WizardSilent or not NoobifyOpen() then
    Exit;
  if MsgBox('{#AppName} is open. Setup will close it to update it, and can open the new version when it''s done.', mbInformation, MB_OKCANCEL) <> IDOK then
  begin
    Result := 'Close {#AppName}, then click Back and Next to go on.';
    Exit;
  end;
  { Asked to close as if its window's X were clicked, then made to. }
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM {#AppExe}', ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code);
  if AllClosed() then
    Exit;
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExe}', ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code);
  if not AllClosed() then
    Result := '{#AppName} could not be closed. Close it, then click Back and Next to go on.';
end;

{ The uninstaller cannot remove a noobify that is running. Asked, a person can close
  it; a silent run gives up and leaves everything as it was. }
function InitializeUninstall(): Boolean;
begin
  Result := True;
  while Result and Running() do
    Result := (not UninstallSilent) and (MsgBox('{#AppName} is running.' + #13#10#13#10 + 'Close it, then click OK to go on, or Cancel to keep it installed.', mbError, MB_OKCANCEL) = IDOK);
end;

{ Settings, history and saved songs live apart from the program and outlast it,
  unless the person says otherwise. A silent uninstall never asks and never deletes. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usUninstall) and not UninstallSilent then
    DeleteSettings := MsgBox('Also delete your {#AppName} settings, history and saved songs?' + #13#10#13#10 + 'Choose No to keep them for the next time {#AppName} is installed.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
  if (CurUninstallStep = usPostUninstall) and DeleteSettings then
    DelTree(ExpandConstant('{userappdata}\{#AppName}'), True, True, True);
end;
