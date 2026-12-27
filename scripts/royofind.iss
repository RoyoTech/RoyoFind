; Instalador oficial de usuario para RoyoFind (sin administrador).
; Genera dist\RoyoFind-Setup-v1.2.0.exe
;
; Compilar:
;   ISCC.exe scripts\royofind.iss

#define MyAppName "RoyoFind"
#define MyAppVersion "1.2.0"
#define MyAppPublisher "RoyoTech"
#define MyAppURL "https://github.com/RoyoTech/RoyoFind"
#define MyAppExeName "busca.exe"

[Setup]
AppId={{8D6B4C71-9E2D-4C8A-B8A9-3F7E1A2C5D90}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=RoyoFind-Setup-v{#MyAppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
UninstallDisplayIcon={app}\{#MyAppExeName}

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LEEME.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "update.ps1"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\Actualizar {#MyAppName}"; Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\update.ps1"""; WorkingDir: "{app}"
Name: "{group}\Desinstalar {#MyAppName}"; Filename: "{uninstallexe}"

[Registry]
; Arranque silencioso con Windows para que Ctrl+Alt+F funcione siempre sin abrir la app a mano.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#MyAppName}"; ValueData: """{app}\{#MyAppExeName}"" --oculto"; Flags: uninsdeletevalue

[Run]
; Arranca en segundo plano al terminar la instalacion: Ctrl+Alt+F listo inmediatamente.
Filename: "{app}\{#MyAppExeName}"; Parameters: "--oculto"; WorkingDir: "{app}"; Flags: nowait postinstall runhidden; Description: "Iniciar {#MyAppName} en segundo plano (Ctrl+Alt+F listo ahora)"
