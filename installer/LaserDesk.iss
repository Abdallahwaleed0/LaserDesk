; Inno Setup script: builds LaserDesk-Rust-Setup-<version>.exe, a normal Windows installer
; (Next > Next > Install) with Start menu and desktop shortcuts and an uninstaller in Settings > Apps.
; It installs beside LaserDesk 0.23 (another folder and another id), so both can stay on one PC.
;
; How to build it on Windows:
;   1. Install Inno Setup 6 (free).
;   2. Put this folder next to LaserDesk.exe, as it is in the zip.
;   3. Right-click LaserDesk.iss, "Compile". The installer appears in installer\Output.
;
; NOT TESTED: this script was written on Linux and has not been compiled yet.

#ifndef AppVer
  #define AppVer "1.0.0-alpha.13"
#endif

[Setup]
AppId={{3B0C6E57-2F4A-4E0B-9D7C-51A8E6C4F2B9}
AppName=LaserDesk (Rust)
AppVersion={#AppVer}
AppVerName=LaserDesk (Rust) {#AppVer}
AppPublisher=LaserDesk
DefaultDirName={autopf}\LaserDesk Rust
DefaultGroupName=LaserDesk (Rust)
DisableProgramGroupPage=yes
OutputDir=Output
OutputBaseFilename=LaserDesk-Rust-Setup-{#AppVer}
SetupIconFile=laserdesk.ico
UninstallDisplayIcon={app}\LaserDesk.exe
UninstallDisplayName=LaserDesk (Rust)
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "openprojects"; Description: "Open .gfm projects with this version"; Flags: unchecked

[Files]
Source: "..\LaserDesk.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\WEBSITE_SETUP.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\FONT-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\examples\*"; DestDir: "{app}\examples"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\website_addon\*"; DestDir: "{app}\website_addon"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\LaserDesk (Rust)"; Filename: "{app}\LaserDesk.exe"
Name: "{group}\Uninstall LaserDesk (Rust)"; Filename: "{uninstallexe}"
Name: "{autodesktop}\LaserDesk (Rust)"; Filename: "{app}\LaserDesk.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\.gfm"; ValueType: string; ValueName: ""; ValueData: "LaserDeskRust.Project"; Flags: uninsdeletevalue; Tasks: openprojects
Root: HKA; Subkey: "Software\Classes\LaserDeskRust.Project"; ValueType: string; ValueName: ""; ValueData: "LaserDesk project"; Flags: uninsdeletekey; Tasks: openprojects
Root: HKA; Subkey: "Software\Classes\LaserDeskRust.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\LaserDesk.exe,0"; Tasks: openprojects
Root: HKA; Subkey: "Software\Classes\LaserDeskRust.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\LaserDesk.exe"" ""%1"""; Tasks: openprojects

[Run]
Filename: "{app}\LaserDesk.exe"; Description: "{cm:LaunchProgram,LaserDesk}"; Flags: nowait postinstall skipifsilent
