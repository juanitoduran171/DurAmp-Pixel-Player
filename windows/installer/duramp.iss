; Instalador de DurAmp. Lo compila build.ps1, que define Version, Stage, Icon y OutDir.

[Setup]
AppId={{6B1B7E0C-5B0E-4C55-9C6E-6D0A6E7A17D1}
AppName=DurAmp Pixel Player
AppVersion={#Version}
AppVerName=DurAmp Pixel Player {#Version}
AppPublisher=Juanito Durán
AppPublisherURL=https://github.com/juanitoduran171/DurAmp-Pixel-Player
VersionInfoVersion={#Version}
; Solo para este usuario: no pide administrador
PrivilegesRequired=lowest
DefaultDirName={autopf}\DurAmp
DisableProgramGroupPage=yes
DisableWelcomePage=no
LicenseFile={#Stage}\LICENSE.txt
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Si DurAmp está abierto al actualizar, lo cierra (y guarda sus ajustes)
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\DurAmp.exe
UninstallDisplayName=DurAmp Pixel Player
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir={#OutDir}
OutputBaseFilename=DurAmp-{#Version}-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[CustomMessages]
en.Types=File types with DurAmp icon and "Open with":
es.Types=Tipos de archivo con icono de DurAmp y "Abrir con":
en.AllTypes=All
es.AllTypes=Todos
en.SkinType=WSZ (skins)
es.SkinType=WSZ (skins)
en.Integrating=Adding file types to Windows...
es.Integrating=Integrando los tipos de archivo en Windows...
en.MakeDefault=Choose DurAmp as the default player (opens Windows Settings)
es.MakeDefault=Elegir DurAmp como reproductor predeterminado (abre Configuración de Windows)
en.CloseFirst=DurAmp is open. Close it and press OK to continue.
es.CloseFirst=DurAmp está abierto. Ciérralo y pulsa Aceptar para continuar.
en.DeleteData=Do you also want to delete your DurAmp settings, playlist, favorites and imported skins?%n%nYour music is not touched.
es.DeleteData=¿Quieres borrar también tus ajustes, lista, favoritos y skins importados de DurAmp?%n%nTu música no se toca.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "types"; Description: "{cm:AllTypes}"; GroupDescription: "{cm:Types}"
Name: "types\mp3"; Description: "MP3"
Name: "types\flac"; Description: "FLAC"
Name: "types\wav"; Description: "WAV"
Name: "types\m4a"; Description: "M4A"
Name: "types\aac"; Description: "AAC"
Name: "types\ogg"; Description: "OGG"
Name: "types\oga"; Description: "OGA"
Name: "types\opus"; Description: "OPUS"
Name: "types\mp4"; Description: "MP4"
Name: "types\wsz"; Description: "{cm:SkinType}"

[Files]
Source: "{#Stage}\DurAmp.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\DurAmp"; Filename: "{app}\DurAmp.exe"
Name: "{autodesktop}\DurAmp"; Filename: "{app}\DurAmp.exe"; Tasks: desktopicon

[Registry]
; Restos de la primera versión del instalador, que usaba un solo tipo para toda la música
Root: HKCU; Subkey: "Software\Classes\DurAmp.Audio"; Flags: deletekey dontcreatekey
Root: HKCU; Subkey: "Software\Classes\DurAmp.Skin"; Flags: deletekey dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.mp3\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Audio"; Flags: deletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.flac\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Audio"; Flags: deletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.wav\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Audio"; Flags: deletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.m4a\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Audio"; Flags: deletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.aac\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Audio"; Flags: deletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.ogg\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Audio"; Flags: deletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.oga\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Audio"; Flags: deletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.opus\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Audio"; Flags: deletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.mp4\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Audio"; Flags: deletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\.wsz\OpenWithProgids"; ValueType: none; ValueName: "DurAmp.Skin"; Flags: deletevalue dontcreatekey
[Run]
; La app integra las extensiones ella misma, igual que desde su menú
Filename: "{app}\DurAmp.exe"; Parameters: "--types={code:ChosenTypes}"; StatusMsg: "{cm:Integrating}"
Filename: "{app}\DurAmp.exe"; Description: "{cm:LaunchProgram,DurAmp}"; Flags: nowait postinstall skipifsilent
Filename: "ms-settings:defaultapps?registeredAppUser=DurAmp"; Description: "{cm:MakeDefault}"; Flags: shellexec nowait postinstall skipifsilent unchecked; Check: AnyType

[UninstallRun]
Filename: "{app}\DurAmp.exe"; Parameters: "--types="; RunOnceId: "Types"

[Code]
const
  Types = 'mp3,flac,wav,m4a,aac,ogg,oga,opus,mp4,wsz';
var
  TypesRead: Boolean;

function TypeAt(I: Integer): String;
var
  List: TStringList;
begin
  List := TStringList.Create;
  List.CommaText := Types;
  if I < List.Count then
    Result := List[I];
  List.Free;
end;

function ChosenTypes(Param: String): String;
var
  I: Integer;
begin
  I := 0;
  while TypeAt(I) <> '' do begin
    if WizardIsTaskSelected('types\' + TypeAt(I)) then
      Result := Result + TypeAt(I) + ',';
    I := I + 1;
  end;
end;

function AnyType(): Boolean;
begin
  Result := ChosenTypes('') <> '';
end;

{ Al actualizar, se respeta lo que se haya cambiado desde el menú de la app }
procedure CurPageChanged(Page: Integer);
var
  I: Integer;
begin
  if (Page <> wpSelectTasks) or TypesRead then
    exit;
  TypesRead := True;
  if not FileExists(ExpandConstant('{app}\DurAmp.exe')) or RegKeyExists(HKCU, 'Software\Classes\DurAmp.Audio') then
    exit;
  WizardSelectTasks('!types');
  I := 0;
  while TypeAt(I) <> '' do begin
    if RegKeyExists(HKCU, 'Software\Classes\DurAmp.' + TypeAt(I)) then
      WizardSelectTasks('types\' + TypeAt(I));
    I := I + 1;
  end;
end;

function InitializeUninstall(): Boolean;
begin
  Result := True;
  while Result and CheckForMutexes('DurAmpInstalled') do
    Result := SuppressibleMsgBox(CustomMessage('CloseFirst'), mbError, MB_OKCANCEL, IDCANCEL) = IDOK;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Data: String;
begin
  Data := ExpandConstant('{userappdata}\DurAmp');
  if (Step = usPostUninstall) and DirExists(Data) then
    if SuppressibleMsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(Data, True, True, True);
end;
