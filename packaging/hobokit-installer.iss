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

[Files]
Source: "{#PayloadDir}\HoboKit.exe"; DestDir: "{app}"; Flags: replacesameversion
Source: "{#PayloadDir}\*"; Excludes: "\HoboKit.exe"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
#ifdef SmokeRoot
Name: "{#SmokeRoot}\menu\HoboKit"; Filename: "{app}\HoboKit.exe"; WorkingDir: "{app}"
#else
Name: "{group}\HoboKit"; Filename: "{app}\HoboKit.exe"; WorkingDir: "{app}"
#endif

[Code]
const
  GenericWrite = $40000000;
  OpenExisting = 3;
  ErrorFileNotFound = 2;
  ErrorPathNotFound = 3;
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunValue = 'VerseKit';

function CreateFileForProbe(Name: String; Access, Share: Cardinal; Security: NativeUInt;
  Creation, Flags: Cardinal; Template: NativeUInt): NativeInt;
  external 'CreateFileW@kernel32.dll stdcall';
function CloseProbeHandle(Handle: NativeInt): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

#ifdef SmokeRoot
// The isolated compiler invocation alone includes this code. Redirect even Inno's
// uninstall registration into a file-backed, process-local registry hive.
function LoadSmokeHive(Name: String; var Key: NativeUInt; Access, Options, Reserved: Cardinal): LongInt;
  external 'RegLoadAppKeyW@advapi32.dll stdcall';
function OverrideSmokeHive(Root, Key: NativeUInt): LongInt;
  external 'RegOverridePredefKey@advapi32.dll stdcall';
function CloseSmokeHive(Key: NativeUInt): LongInt;
  external 'RegCloseKey@advapi32.dll stdcall';

function UseSmokeHive: Boolean;
var
  Key: NativeUInt;
  Status: LongInt;
begin
  Status := LoadSmokeHive('{#SmokeRoot}\setup.hiv', Key, $F003F, 0, 0);
  if Status = 0 then
  begin
    Status := OverrideSmokeHive(NativeUInt($80000001), Key);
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
  Probe: NativeInt;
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

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  ProgramFile, StartCommand, QuotedProgram: String;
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
    // Match only commands for the default profile. A copied profile can use the same EXE with --daten.
    QuotedProgram := '"' + ProgramFile + '"';
    if RegQueryStringValue(HKCU, RunKey, RunValue, StartCommand) and
      ((StartCommand = QuotedProgram) or
       (StartCommand = QuotedProgram + ' "--systemstart"') or
       (StartCommand = QuotedProgram + ' --systemstart')) then
    begin
      if not RegDeleteValue(HKCU, RunKey, RunValue) then
        Log('Could not remove the VerseKit Run value.');
    end;
  end;
end;
