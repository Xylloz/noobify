; The installer for noobify, built by package.sh with Inno Setup 6:
;   ISCC /DAppVersion=0.1.1 /DSourceDir=<the packaged folder> /DIconFile=<noobify.ico> /DOutputName=<file name> installer.iss
; It installs for the current user only, so it never asks for administrator rights, and
; noobify can keep the yt-dlp in its own tools folder up to date.

#define AppName "noobify"
#define AppExe "noobify.exe"

[Setup]
; Identifies noobify to Windows across versions: a newer installer upgrades in place.
AppId={{6B1F4C0E-52A7-4E0B-9C3D-7E1A0D5B8F42}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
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
; The name noobify holds while it runs (see already_running in src/main.rs), so
; setup and the uninstaller ask for it to be closed first.
AppMutex=noobify-is-running

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; README.txt is about the zip (unzip, then run), so it stays out.
Source: "{#SourceDir}\*"; DestDir: "{app}"; Excludes: "README.txt"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; yt-dlp replaces itself here when it updates, leaving files setup did not install.
Type: filesandordirs; Name: "{app}\tools"
