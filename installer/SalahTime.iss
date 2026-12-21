; Optional per-user installer for SalahTime (Inno Setup 6).
; 1. Run scripts\publish.ps1 to create artifacts\SalahTime-win-x64.
; 2. Open this file in Inno Setup and compile it, or run: ISCC.exe installer\SalahTime.iss

#define AppName "SalahTime"
#ifndef AppVersion
  #define AppVersion "2.1.2"
#endif
#define AppExe "SalahTime.exe"

[Setup]
AppId={{6F1B7A52-3E8C-4F0B-9B7E-2E6D3E9A1C11}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppName}
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
OutputDir=..\artifacts
OutputBaseFilename=SalahTime-Setup-{#AppVersion}-x64
Compression=lzma2
SolidCompression=yes
UninstallDisplayIcon={app}\{#AppExe}
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "..\artifacts\SalahTime-win-x64\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
; The AppUserModelID must match `APP_USER_MODEL_ID` in shell-windows/src/notifications.rs:
; Windows uses it to show "SalahTime" and the app icon on native prayer notifications.
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "SalahTime.App"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon; AppUserModelID: "SalahTime.App"

[Run]
Filename: "{app}\{#AppExe}"; Description: "Start {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Settings and the daily cache stay on purpose: they contain no secrets and let a reinstall keep the user's setup.
; Delete the legacy %LocalAppData%\SalahTray folder manually to remove settings, cache, and custom sounds completely.
