#define MyAppName "AudioConvert"
#define MyAppVersion "0.1.1"
#define MyAppPublisher "brocass"
#define MyAppURL "https://github.com/brocass/audioconvert"
#define MyAppExeName "audioconvert.exe"
#define MyAppIcon "audioconvert.ico"

[Setup]
AppId=A055EE3B-1342-40BD-9EEC-A3BDF6A77530
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={localappdata}\{#MyAppName}
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
UninstallDisplayIcon={app}\{#MyAppIcon}
SetupIconFile=..\icons\{#MyAppIcon}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
MinVersion=10.0
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
OutputBaseFilename=audioconvert-windows-setup

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop icon"; GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
Source: "..\target\windows\work\payload\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[InstallDelete]
Type: files; Name: "{app}\install-windows.ps1"
Type: files; Name: "{app}\uninstall-windows.ps1"

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppIcon}"; WorkingDir: "{app}"; Comment: "Batch audio converter and tag editor"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppIcon}"; WorkingDir: "{app}"; Comment: "Batch audio converter and tag editor"; Tasks: desktopicon

[Code]
procedure AddVerb(const RegPath, Command, Icon: string);
begin
  RegWriteStringValue(HKEY_CURRENT_USER, RegPath, '', 'Add to AudioConvert');
  RegWriteStringValue(HKEY_CURRENT_USER, RegPath, 'Icon', Icon);
  RegWriteStringValue(HKEY_CURRENT_USER, RegPath, 'MultiSelectModel', 'Player');
  RegWriteStringValue(HKEY_CURRENT_USER, RegPath + '\command', '', Command);
end;

procedure RemoveVerb(const RegPath: string);
begin
  RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, RegPath);
end;

procedure InstallMenus;
var
  Exts: TStringList;
  I: Integer;
  AppDir, Exe, Icon, Command, RegPath, OldKey: string;
begin
  AppDir := ExpandConstant('{app}');
  Exe := AppDir + '\{#MyAppExeName}';
  Icon := '"' + AppDir + '\{#MyAppIcon}"';

  Exts := TStringList.Create;
  try
    Exts.Add('.mp3');
    Exts.Add('.flac');
    Exts.Add('.wav');
    Exts.Add('.ogg');
    Exts.Add('.opus');
    Exts.Add('.m4a');
    Exts.Add('.m4b');
    Exts.Add('.aac');
    Exts.Add('.wma');
    Exts.Add('.aif');
    Exts.Add('.aiff');
    Exts.Add('.wv');

    for I := 0 to Exts.Count - 1 do
    begin
      RegPath := 'Software\Classes\SystemFileAssociations\' + Exts[I] + '\shell\AudioConvert';
      AddVerb(RegPath, '"' + Exe + '" "%1"', Icon);
    end;
  finally
    Exts.Free;
  end;

  AddVerb('Software\Classes\Directory\shell\AudioConvert', '"' + Exe + '" "%1"', Icon);
  AddVerb('Software\Classes\Directory\Background\shell\AudioConvert', '"' + Exe + '" "%V"', Icon);

  { Remove the uninstall entry left by the old per-user PowerShell installer. }
  OldKey := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\AudioConvert';
  RegDeleteValue(HKEY_CURRENT_USER, OldKey, 'DisplayName');
  RegDeleteValue(HKEY_CURRENT_USER, OldKey, 'DisplayVersion');
  RegDeleteValue(HKEY_CURRENT_USER, OldKey, 'Publisher');
  RegDeleteValue(HKEY_CURRENT_USER, OldKey, 'DisplayIcon');
  RegDeleteValue(HKEY_CURRENT_USER, OldKey, 'InstallLocation');
  RegDeleteValue(HKEY_CURRENT_USER, OldKey, 'UninstallString');
  RegDeleteValue(HKEY_CURRENT_USER, OldKey, 'NoModify');
  RegDeleteValue(HKEY_CURRENT_USER, OldKey, 'NoRepair');
  RegDeleteKeyIfEmpty(HKEY_CURRENT_USER, OldKey);
end;

procedure RemoveMenus;
var
  Exts: TStringList;
  I: Integer;
  RegPath: string;
begin
  Exts := TStringList.Create;
  try
    Exts.Add('.mp3');
    Exts.Add('.flac');
    Exts.Add('.wav');
    Exts.Add('.ogg');
    Exts.Add('.opus');
    Exts.Add('.m4a');
    Exts.Add('.m4b');
    Exts.Add('.aac');
    Exts.Add('.wma');
    Exts.Add('.aif');
    Exts.Add('.aiff');
    Exts.Add('.wv');

    for I := 0 to Exts.Count - 1 do
    begin
      RegPath := 'Software\Classes\SystemFileAssociations\' + Exts[I] + '\shell\AudioConvert';
      RemoveVerb(RegPath);
    end;
  finally
    Exts.Free;
  end;

  RemoveVerb('Software\Classes\Directory\shell\AudioConvert');
  RemoveVerb('Software\Classes\Directory\Background\shell\AudioConvert');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    InstallMenus;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveMenus;
end;
