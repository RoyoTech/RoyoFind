; Instalador oficial de usuario para RoyoFind (sin administrador).
; Genera dist\RoyoFind-Setup-v1.2.2.exe
;
; Compilar:
;   ISCC.exe scripts\royofind.iss

#define MyAppName "RoyoFind"
#define MyAppVersion "1.2.2"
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
SetupIconFile=..\assets\royofind.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=no
UninstallDisplayIcon={app}\royofind.ico

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\royofind.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LEEME.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "update.ps1"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\royofind.ico"
Name: "{group}\Actualizar {#MyAppName}"; Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\update.ps1"""; WorkingDir: "{app}"; IconFilename: "{app}\royofind.ico"
Name: "{group}\Desinstalar {#MyAppName}"; Filename: "{uninstallexe}"; IconFilename: "{app}\royofind.ico"

[Registry]
; Arranque silencioso con Windows para que Ctrl+Alt+F funcione siempre sin abrir la app a mano.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#MyAppName}"; ValueData: """{app}\{#MyAppExeName}"" --oculto"; Flags: uninsdeletevalue

[Run]
; Arranca en segundo plano al terminar la instalacion: Ctrl+Alt+F listo inmediatamente.
Filename: "{app}\{#MyAppExeName}"; Parameters: "--oculto"; WorkingDir: "{app}"; Flags: nowait postinstall; Description: "Iniciar {#MyAppName} en segundo plano (Ctrl+Alt+F listo ahora)"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  // Como busca.exe oculta la ventana al recibir WM_CLOSE para mantener Ctrl+Alt+F activo,
  // cerramos el proceso antes de reemplazar el binario para evitar que el instalador se quede esperando.
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM busca.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;
