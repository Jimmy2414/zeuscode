; ZeusCode installer (Inno Setup 6). Build with script\installer.cmd, which passes /DAppVersion.
; Per user, no admin. It installs only ZeusCode; the checked components are downloaded by ZeusCode
; itself on first launch (zeuscode.exe --components ...), verified by SHA-256.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{8295DCA4-A68A-423A-9440-D30FA1DC58A3}
AppName=ZeusCode
AppVersion={#AppVersion}
AppPublisher=Juan I. Muñoz
DefaultDirName={localappdata}\Programs\ZeusCode
DefaultGroupName=ZeusCode
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=Output
OutputBaseFilename=ZeusCode-Setup-{#AppVersion}
SetupIconFile=..\assets\zeuscode.ico
UninstallDisplayIcon={app}\zeuscode.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.Downloads=¿Qué querés que baje ZeusCode? (solo si te falta; versiones oficiales verificadas)
en.Downloads=What should ZeusCode download? (only if missing; verified official versions)
es.Node=Node.js (proyectos JS/TS y el chat con Claude)
en.Node=Node.js (JS/TS projects and the chat with Claude)
es.Git=Git con Bash (panel de Git y terminal)
en.Git=Git with Bash (Git panel and terminal)
es.Arduino=Arduino (compilar y subir a Nano y Pico)
en.Arduino=Arduino (compile and upload to Nano and Pico)
es.Claude=Claude Code (el asistente; se instala con su instalador oficial)
en.Claude=Claude Code (the assistant; uses its official installer)
es.Desktop=Crear un acceso directo en el escritorio
en.Desktop=Create a desktop shortcut
es.Shortcuts=Accesos directos:
en.Shortcuts=Shortcuts:

[Tasks]
Name: "node"; Description: "{cm:Node}"; GroupDescription: "{cm:Downloads}"
Name: "git"; Description: "{cm:Git}"; GroupDescription: "{cm:Downloads}"
Name: "arduino"; Description: "{cm:Arduino}"; GroupDescription: "{cm:Downloads}"
Name: "claude"; Description: "{cm:Claude}"; GroupDescription: "{cm:Downloads}"
Name: "desktopicon"; Description: "{cm:Desktop}"; GroupDescription: "{cm:Shortcuts}"; Flags: unchecked

[Files]
Source: "..\target\release\zeuscode.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\ZeusCode"; Filename: "{app}\zeuscode.exe"
Name: "{userdesktop}\ZeusCode"; Filename: "{app}\zeuscode.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\zeuscode.exe"; Parameters: "{code:ComponentsArg}"; Description: "{cm:LaunchProgram,ZeusCode}"; Flags: nowait postinstall skipifsilent

[Code]
{ "--components node,git" with the checked downloads; empty when none is checked. }
function ComponentsArg(Param: String): String;
var
  List: String;
begin
  List := '';
  if WizardIsTaskSelected('node') then List := List + 'node,';
  if WizardIsTaskSelected('git') then List := List + 'git,';
  if WizardIsTaskSelected('arduino') then List := List + 'arduino,';
  if WizardIsTaskSelected('claude') then List := List + 'claude,';
  if List = '' then
    Result := ''
  else
    Result := '--components ' + Copy(List, 1, Length(List) - 1);
end;
