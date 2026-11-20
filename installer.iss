; The installer for noobify, built by package.sh with Inno Setup 6:
;   ISCC /DAppVersion=0.1.1 /DSourceDir=<the packaged folder> /DIconFile=<noobify.ico> /DOutputName=<file name> installer.iss
; It installs for the current user only, so it never asks for administrator rights, and
; noobify can keep the yt-dlp in its own tools folder up to date.

#define AppName "noobify"
#define AppExe "noobify.exe"
#define Publisher "xylloz"

[Setup]
; Identifies noobify to Windows across versions: a newer installer upgrades in place.
AppId={{6B1F4C0E-52A7-4E0B-9C3D-7E1A0D5B8F42}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#Publisher}
AppCopyright=Copyright (c) 2026 {#Publisher}
; What Explorer shows for the setup program itself.
VersionInfoVersion={#AppVersion}
VersionInfoProductVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoCompany={#Publisher}
VersionInfoDescription={#AppName} setup
VersionInfoCopyright=Copyright (c) 2026 {#Publisher}
LicenseFile=LICENSE
DefaultDirName={localappdata}\Programs\{#AppName}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=auto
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

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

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
