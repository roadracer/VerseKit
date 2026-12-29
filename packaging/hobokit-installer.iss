; HoboKit Windows installer. Compile with PayloadDir pointing to the verified ZIP's HoboKit folder.
; Copyright (C) 2026 HoboKit contributors
; SPDX-License-Identifier: GPL-3.0-only

#ifndef PayloadDir
  #error PayloadDir must be the HoboKit folder from the verified release archive
#endif
#ifndef AppVersion
  #error AppVersion must be the displayed HoboKit release version
#endif
#ifndef FileVersion
  #error FileVersion must be the four-part Windows release version
#endif
#ifndef InstallationId
  #define InstallationId "HoboKit"
#endif
#if GetVersionNumbersString(PayloadDir + "\HoboKit.exe") != FileVersion
  #error FileVersion must match the fixed version of the payload HoboKit.exe
#endif

[Setup]
AppId={#InstallationId}
AppName=HoboKit
AppVersion={#AppVersion}
AppPublisher=Hobo Security
AppPublisherURL=https://github.com/roadracer/VerseKit
AppSupportURL=https://github.com/roadracer/VerseKit/issues
AppUpdatesURL=https://github.com/roadracer/VerseKit/releases/latest
VersionInfoVersion={#FileVersion}
VersionInfoProductVersion={#FileVersion}
VersionInfoProductTextVersion={#AppVersion}
VersionInfoProductName=HoboKit
VersionInfoCopyright=Copyright (C) 2026 Xharig and HoboKit contributors. GPL-3.0-only
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
#ifdef SmokeRoot
DefaultDirName={#SmokeRoot}\installed
#else
DefaultDirName={localappdata}\Programs\HoboKit
#endif
DefaultGroupName={#InstallationId}
DisableWelcomePage=no
DisableProgramGroupPage=yes
AllowNoIcons=yes
CloseApplications=no
RestartApplications=no
; The shell reads the icons again when the installation replaced an older HoboKit.
ChangesAssociations=yes
SetupMutex={#InstallationId}.Setup
UninstallDisplayIcon={app}\HoboKit.exe
SetupIconFile=..\icon.ico
OutputDir=..\dist
OutputBaseFilename=HoboKit-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ShowLanguageDialog=no

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Messages]
russian.WelcomeLabel2=Мастер установит [name/ver] для текущего пользователя.%n%nЕсли HoboKit уже запущен, закройте его перед продолжением.

[CustomMessages]
russian.CannotAccessExecutable=Не удалось получить доступ к файлу %1. Если HoboKit запущен, закройте его и повторите попытку.
russian.CannotReadVersion=Не удалось определить версию файла %1. Укажите другой каталог установки.
russian.NewerVersion=В выбранном каталоге уже установлена более новая версия HoboKit (%1). Укажите другой каталог установки.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#PayloadDir}\HoboKit.exe"; DestDir: "{app}"; Flags: replacesameversion
Source: "{#PayloadDir}\*"; Excludes: "\HoboKit.exe"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[UninstallDelete]
; The program may have fetched newer models into this folder of its own.
Type: filesandordirs; Name: "{app}\holo"

[Icons]
#ifdef SmokeRoot
Name: "{#SmokeRoot}\menu\HoboKit"; Filename: "{app}\HoboKit.exe"; WorkingDir: "{app}"
Name: "{#SmokeRoot}\desktop\HoboKit"; Filename: "{app}\HoboKit.exe"; WorkingDir: "{app}"; Tasks: desktopicon
#else
Name: "{group}\HoboKit"; Filename: "{app}\HoboKit.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\HoboKit"; Filename: "{app}\HoboKit.exe"; WorkingDir: "{app}"; Tasks: desktopicon
#endif

[Code]
const
  GenericWrite = $40000000;
  OpenExisting = 3;
  ErrorFileNotFound = 2;
  ErrorPathNotFound = 3;
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunValue = 'VerseKit';

function CreateFileForProbe(Name: String; Access, Share: Cardinal; Security: UINT_PTR;
  Creation, Flags: Cardinal; Template: UINT_PTR): INT_PTR;
  external 'CreateFileW@kernel32.dll stdcall'; // privacy-ok: Pascal Script DLL import
function CloseProbeHandle(Handle: INT_PTR): BOOL;
  external 'CloseHandle@kernel32.dll stdcall'; // privacy-ok: Pascal Script DLL import

#ifdef SmokeRoot
// The isolated compiler invocation alone includes this code. Redirect even Inno's
// uninstall registration into a file-backed, process-local registry hive.
function LoadSmokeHive(Name: String; var Key: UINT_PTR; Access, Options, Reserved: Cardinal): LongInt;
  external 'RegLoadAppKeyW@advapi32.dll stdcall'; // privacy-ok: Pascal Script DLL import
function OverrideSmokeHive(Root, Key: UINT_PTR): LongInt;
  external 'RegOverridePredefKey@advapi32.dll stdcall'; // privacy-ok: Pascal Script DLL import
function CloseSmokeHive(Key: UINT_PTR): LongInt;
  external 'RegCloseKey@advapi32.dll stdcall'; // privacy-ok: Pascal Script DLL import

function UseSmokeHive: Boolean;
var
  Key: UINT_PTR;
  Status: LongInt;
begin
  Status := LoadSmokeHive('{#SmokeRoot}\setup.hiv', Key, $F003F, 0, 0);
  if Status = 0 then
  begin
    Status := OverrideSmokeHive(UINT_PTR(INT_PTR(LongInt($80000001))), Key);
    CloseSmokeHive(Key);
  end;
  Result := Status = 0;
  if not Result then
    Log(Format('Could not redirect HKCU to the smoke hive (%d).', [Status]));
end;

function InitializeSetup: Boolean;
begin
  Result := UseSmokeHive;
end;

function InitializeUninstall: Boolean;
begin
  Result := UseSmokeHive;
end;
#endif

function ExecutableBlocked(const ProgramFile: String): Boolean;
var
  Probe: INT_PTR;
  Error: LongInt;
begin
  // A mapped executable cannot be opened for writing, even when the process has no window.
  Probe := CreateFileForProbe(ProgramFile, GenericWrite, 0, 0, OpenExisting, 0, 0);
  if Probe = -1 then
  begin
    Error := DLLGetLastError;
    Result := (Error <> ErrorFileNotFound) and (Error <> ErrorPathNotFound);
  end
  else
  begin
    CloseProbeHandle(Probe);
    Result := False;
  end;
end;

function InstallationError: String;
var
  ProgramFile: String;
  InstalledVersion, SetupVersion: Int64;
begin
  Result := '';
  ProgramFile := ExpandConstant('{app}\HoboKit.exe');
  if ExecutableBlocked(ProgramFile) then
    Result := FmtMessage(CustomMessage('CannotAccessExecutable'), [ProgramFile])
  else if FileExists(ProgramFile) then
  begin
    if not GetPackedVersion(ProgramFile, InstalledVersion) then
      Result := FmtMessage(CustomMessage('CannotReadVersion'), [ProgramFile])
    else if StrToVersion('{#FileVersion}', SetupVersion) and
      (ComparePackedVersion(InstalledVersion, SetupVersion) > 0) then
      Result := FmtMessage(CustomMessage('NewerVersion'), [VersionToStr(InstalledVersion)]);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := InstallationError;
  if Result <> '' then
    Log(Result);
end;

procedure CurStepChanged(Step: TSetupStep);
var
  Error: String;
begin
  if Step = ssInstall then
  begin
    Error := InstallationError;
    if Error <> '' then
    begin
      Log(Error);
      SuppressibleMsgBox(Error, mbError, MB_OK, IDOK);
      Abort;
    end;
  end;
end;

function RunSpace(Character: Char): Boolean;
begin
  Result := (Character = ' ') or (Character = #9);
end;

function OwnRunCommand(const Command, ProgramFile: String): Boolean;
var
  Executable, Arguments: String;
  FirstArgument, LastArgument: Integer;
begin
  Result := False;
  if (Command = '') or (Pos(#0, Command) <> 0) then
    Exit;

  if Command[1] = '"' then
  begin
    FirstArgument := Pos('"', Copy(Command, 2, Length(Command)));
    if FirstArgument = 0 then
      Exit;
    Executable := Copy(Command, 2, FirstArgument - 1);
    FirstArgument := FirstArgument + 2;
  end
  else
  begin
    FirstArgument := 1;
    while FirstArgument <= Length(Command) do
    begin
      if RunSpace(Command[FirstArgument]) then
        Break;
      FirstArgument := FirstArgument + 1;
    end;
    Executable := Copy(Command, 1, FirstArgument - 1);
  end;

  // Only an executable and the optional exact default-profile flag are ours.
  if FirstArgument <= Length(Command) then
    if not RunSpace(Command[FirstArgument]) then
      Exit;
  while FirstArgument <= Length(Command) do
  begin
    if not RunSpace(Command[FirstArgument]) then
      Break;
    FirstArgument := FirstArgument + 1;
  end;
  LastArgument := Length(Command);
  while LastArgument >= FirstArgument do
  begin
    if not RunSpace(Command[LastArgument]) then
      Break;
    LastArgument := LastArgument - 1;
  end;
  Arguments := Copy(Command, FirstArgument, LastArgument - FirstArgument + 1);
  if (Arguments <> '') and (Arguments <> '--systemstart') and (Arguments <> '"--systemstart"') then
    Exit;

  Executable := PathNormalizeSlashes(Executable);
  if ((Copy(Executable, 2, 2) <> ':\') and (Copy(Executable, 1, 2) <> '\\')) or
    (Copy(Executable, 1, 4) = '\\?\') or (Copy(Executable, 1, 4) = '\\.\') or
    (Pos('"', Executable) <> 0) then
    Exit;
  try
    Executable := ExpandFileName(Executable);
    // A case-sensitive directory may still contain another file at this spelling.
    if PathSame(Executable, ExpandFileName(ProgramFile)) then
      Result := not FileExists(Executable);
  except
    Log('Could not normalize the VerseKit Run value.');
  end;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  ProgramFile, StartCommand: String;
  CanRemove: Boolean;
begin
  ProgramFile := ExpandConstant('{app}\HoboKit.exe');
  if Step = usUninstall then
  begin
    // Remove the executable after confirmation, before Inno removes the shortcut or registration.
    // If a process opens the executable between the probe and deletion, deletion fails too.
    CanRemove := not ExecutableBlocked(ProgramFile);
    if CanRemove and FileExists(ProgramFile) then
      CanRemove := DeleteFile(ProgramFile);
    if not CanRemove then
    begin
      Log('Uninstall blocked by ' + ProgramFile);
      SuppressibleMsgBox(FmtMessage(CustomMessage('CannotAccessExecutable'), [ProgramFile]), mbError, MB_OK, IDOK);
      Abort;
    end;
  end
  else if Step = usPostUninstall then
  begin
    if RegQueryStringValue(HKCU, RunKey, RunValue, StartCommand) and OwnRunCommand(StartCommand, ProgramFile) then
    begin
      if not RegDeleteValue(HKCU, RunKey, RunValue) then
        Log('Could not remove the VerseKit Run value.');
    end;
  end;
end;
