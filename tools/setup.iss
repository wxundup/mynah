; The setup people download, and with /DSmall the update without the networks. Built by tools/release.py.
#define Id "7D0E6C1B-5B0A-4B2E-9C51-6B1F3C0E9A47"
[Setup]
AppId={{{#Id}}
AppName=Mynah
AppVersion={#Version}
AppVerName=Mynah {#Version}
AppPublisher=wxundup
AppPublisherURL=https://github.com/wxundup/mynah
VersionInfoVersion={#Version}
DefaultDirName={autopf}\Mynah
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
DisableWelcomePage=no
; NVIDIA's software and the networks compiled for this card come later.
ExtraDiskSpaceRequired=1500000000
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.19041
SetupMutex=MynahSetup
AppMutex=Mynah
CloseApplications=no
ChangesAssociations=yes
UninstallDisplayIcon={app}\mynah.exe
SetupIconFile=..\assets\app.ico
WizardStyle=modern dark
WizardBackColor=#0E1112
WizardImageFile=..\assets\setup\side.png
WizardSmallImageFile=..\assets\setup\corner.png
WizardImageBackColor=#0E1112
WizardSmallImageBackColor=#0E1112
SolidCompression=yes
#ifdef Small
Compression=lzma2/max
OutputBaseFilename=Mynah-Update
#else
; Networks hardly get any smaller, however long one tries.
Compression=lzma2/fast
LZMANumBlockThreads=6
OutputBaseFilename=Mynah-Setup
LicenseFile={#Out}\terms.txt
#endif
OutputDir={#Out}

[Messages]
WelcomeLabel1=Talk in another voice
WelcomeLabel2=Mynah turns your microphone into another voice while you talk, for Discord, games and OBS.%n%nYou need an NVIDIA graphics card, RTX 20 series, GTX 16 series or newer, with a recent driver.
WizardLicense=Before you start
LicenseLabel=
LicenseLabel3=Mynah uses software from NVIDIA. Please read this before you go on.
FinishedHeadingLabel=Mynah is installed
FinishedLabel=The first time you open it, Mynah gets the files your graphics card needs. Then it walks you through your microphone and your first voice.
FinishedLabelNoIcons=The first time you open it, Mynah gets the files your graphics card needs. Then it walks you through your microphone and your first voice.
ClickFinish=
SetupAppRunningError=Mynah is open. Close it, then press OK to go on.
UninstallAppRunningError=Mynah is open. Close it, then press OK to go on.

[Tasks]
Name: desktop; Description: "Put Mynah on the desktop"

[Files]
Source: "..\dist\Mynah\mynah.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\Mynah\THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\Mynah\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion
#ifndef Small
Source: "..\dist\Mynah\models\*"; DestDir: "{app}\models"; Flags: ignoreversion
#endif

[Icons]
Name: "{autoprograms}\Mynah"; Filename: "{app}\mynah.exe"
Name: "{autodesktop}\Mynah"; Filename: "{app}\mynah.exe"; Tasks: desktop

[Registry]
; Voices open in Mynah from Explorer. Other programs use .pth too, so Mynah only becomes the default when there is none.
Root: HKCU; Subkey: "Software\Classes\Mynah.Voice"; ValueType: string; ValueData: "Voice for Mynah"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Mynah.Voice\DefaultIcon"; ValueType: string; ValueData: "{app}\mynah.exe,0"
Root: HKCU; Subkey: "Software\Classes\Mynah.Voice\shell\open\command"; ValueType: string; ValueData: """{app}\mynah.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\.pth\OpenWithProgids"; ValueType: string; ValueName: "Mynah.Voice"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.pth"; ValueType: string; ValueData: "Mynah.Voice"; Check: Unclaimed
; In "Open with" for zipped voices too, but never the default for those.
Root: HKCU; Subkey: "Software\Classes\Applications\mynah.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Mynah"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\mynah.exe\SupportedTypes"; ValueType: string; ValueName: ".pth"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\mynah.exe\SupportedTypes"; ValueType: string; ValueName: ".zip"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\mynah.exe\shell\open\command"; ValueType: string; ValueData: """{app}\mynah.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\.zip"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.zip\OpenWithList"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.zip\OpenWithList\mynah.exe"; Flags: uninsdeletekey

[Run]
Filename: "{app}\mynah.exe"; Description: "Open Mynah"; Flags: nowait postinstall skipifsilent
Filename: "{app}\mynah.exe"; Flags: nowait; Check: Updating

[Code]
function Updating: Boolean;
var I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do if CompareText(ParamStr(I), '/UPDATE') = 0 then Result := True;
end;

function Unclaimed: Boolean;
var Who: String;
begin
  Result := not RegQueryStringValue(HKCR, '.pth', '', Who) or (Who = '') or (Who = 'Mynah.Voice');
end;

function InitializeSetup: Boolean;
var Tries: Integer; Home: String;
begin
  Result := True;
  // Mynah started this and is closing right now.
  if Updating then for Tries := 1 to 100 do if CheckForMutexes('Mynah') then Sleep(200);
#ifdef Small
  if not RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#Id}}_is1', 'InstallLocation', Home) or not FileExists(AddBackslash(Home) + 'models\mel.bin') then begin
    SuppressibleMsgBox('This is only an update for a Mynah that is already installed. Get Mynah-Setup.exe from github.com/wxundup/mynah instead.', mbError, MB_OK, IDOK);
    Result := False;
  end;
#endif
end;

function Data: String;
begin
  Result := GetEnv('MYNAH_DATA');
  if Result = '' then Result := ExpandConstant('{localappdata}\Mynah');
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var Who: String;
begin
  if Step <> usPostUninstall then Exit;
  if RegQueryStringValue(HKCU, 'Software\Classes\.pth', '', Who) and (Who = 'Mynah.Voice') then RegDeleteValue(HKCU, 'Software\Classes\.pth', '');
  RegDeleteKeyIfEmpty(HKCU, 'Software\Classes\.pth');
  // What Mynah downloads or builds again by itself.
  DelTree(Data + '\runtime', True, True, True);
  DelTree(Data + '\gpu', True, True, True);
  DelTree(Data + '\update', True, True, True);
  if DirExists(Data) and (SuppressibleMsgBox('Delete your voices and settings too? Press No to keep them for later.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES) then DelTree(Data, True, True, True);
end;
