; Installateur d'AniRust (Inno Setup 6).
; À compiler après `cargo build --release` : ISCC.exe installer\anirust.iss

#define Exe "..\target\release\AniRust.exe"
#define Version GetStringFileInfo(Exe, "ProductVersion")

[Setup]
AppId=AniRust
AppName=AniRust
AppVersion={#Version}
AppVerName=AniRust {#Version}
AppPublisher=mathisadv-cpu
AppPublisherURL=https://github.com/mathisadv-cpu/anirust
VersionInfoVersion={#Version}
; Installation par utilisateur : les mises à jour se font sans droits administrateur.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\AniRust
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
; La fermeture de l'application est attendue par PrepareToInstall.
CloseApplications=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile=..\assets\anirust.ico
UninstallDisplayIcon={app}\AniRust.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\target\installer
OutputBaseFilename=AniRust-Setup

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "Créer un raccourci sur le Bureau"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; AppUserModelID donne leur nom et leur icône aux notifications.
Name: "{userprograms}\AniRust"; Filename: "{app}\AniRust.exe"; AppUserModelID: "mathisadv.AniRust"
Name: "{userdesktop}\AniRust"; Filename: "{app}\AniRust.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\AniRust.exe"; Description: "Lancer AniRust"; Flags: nowait postinstall skipifsilent
Filename: "{app}\AniRust.exe"; Flags: nowait; Check: Relaunch

[UninstallDelete]
; Le cache part avec l'application ; la liste, dans %APPDATA%\AniRust, est conservée.
Type: filesandordirs; Name: "{localappdata}\AniRust\cache"
Type: dirifempty; Name: "{localappdata}\AniRust"

[Code]
function Relaunch: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/RELAUNCH') = 0 then
      Result := True;
end;

function WaitClosed: Boolean;
var
  Tries: Integer;
begin
  Tries := 0;
  while CheckForMutexes('AniRustInstance') and (Tries < 75) do
  begin
    Sleep(200);
    Tries := Tries + 1;
  end;
  Result := not CheckForMutexes('AniRustInstance');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not WizardSilent and CheckForMutexes('AniRustInstance') then
    MsgBox('AniRust est ouvert. Fermez-le, puis cliquez sur OK pour continuer.', mbInformation, MB_OK);
  if not WaitClosed then
    Result := 'AniRust est encore ouvert. Fermez-le, puis réessayez.';
end;

function InitializeUninstall: Boolean;
begin
  Result := not CheckForMutexes('AniRustInstance');
  if not Result then
    MsgBox('AniRust est ouvert. Fermez-le avant de le désinstaller.', mbError, MB_OK);
end;
