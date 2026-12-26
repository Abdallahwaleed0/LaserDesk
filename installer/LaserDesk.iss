; Inno Setup script: builds LaserDesk-Setup-<version>.exe, a normal Windows installer
; (Next > Next > Install) with Start menu and desktop shortcuts and an uninstaller in Settings > Apps.
; It installs beside LaserDesk 0.23 (another folder and another id), so both can stay on one PC.
;
; How to build it:
;   1. Install Inno Setup 6.4 or newer (free). It also works on Linux with Wine.
;   2. Put this folder next to LaserDesk.exe, as it is in the zip.
;   3. Right-click LaserDesk.iss, "Compile". The installer appears in installer\Output.
;
; Installing over an older version keeps the settings: they are in %APPDATA%\LaserDesk, and neither
; the installer nor the uninstaller touches that folder.

#ifndef AppVer
  #define AppVer "1.0.0-alpha.14"
#endif

[Setup]
AppId={{3B0C6E57-2F4A-4E0B-9D7C-51A8E6C4F2B9}
AppName=LaserDesk 1.0
AppVersion={#AppVer}
AppVerName=LaserDesk {#AppVer}
AppPublisher=LaserDesk
DefaultDirName={autopf}\LaserDesk 1.0
DefaultGroupName=LaserDesk 1.0
DisableProgramGroupPage=yes
OutputDir=Output
OutputBaseFilename=LaserDesk-Setup-{#AppVer}
SetupIconFile=laserdesk.ico
UninstallDisplayIcon={app}\LaserDesk.exe
UninstallDisplayName=LaserDesk 1.0
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
CloseApplications=yes
; the program does not start on Windows 7 and 8
MinVersion=10.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "arabic"; MessagesFile: "compiler:Languages\Arabic.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "openprojects"; Description: "Open .gfm projects with this version"; Flags: unchecked

[Files]
Source: "..\LaserDesk.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\WEBSITE_SETUP.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\FONT-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LaserDesk safe graphics.bat"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\examples\*"; DestDir: "{app}\examples"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\website_addon\*"; Excludes: "__pycache__"; DestDir: "{app}\website_addon"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\LaserDesk 1.0"; Filename: "{app}\LaserDesk.exe"
Name: "{group}\LaserDesk 1.0 (safe graphics)"; Filename: "{app}\LaserDesk safe graphics.bat"; IconFilename: "{app}\LaserDesk.exe"
Name: "{group}\Uninstall LaserDesk 1.0"; Filename: "{uninstallexe}"
Name: "{autodesktop}\LaserDesk 1.0"; Filename: "{app}\LaserDesk.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\.gfm"; ValueType: string; ValueName: ""; ValueData: "LaserDesk1.Project"; Flags: uninsdeletevalue; Tasks: openprojects
Root: HKA; Subkey: "Software\Classes\LaserDesk1.Project"; ValueType: string; ValueName: ""; ValueData: "LaserDesk project"; Flags: uninsdeletekey; Tasks: openprojects
Root: HKA; Subkey: "Software\Classes\LaserDesk1.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\LaserDesk.exe,0"; Tasks: openprojects
Root: HKA; Subkey: "Software\Classes\LaserDesk1.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\LaserDesk.exe"" ""%1"""; Tasks: openprojects

[Run]
Filename: "{app}\LaserDesk.exe"; Description: "{cm:LaunchProgram,LaserDesk}"; Flags: nowait postinstall skipifsilent
