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
DefaultDirName={localappdata}\Programs\HoboKit
DefaultGroupName={#InstallationId}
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

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\HoboKit"; Filename: "{app}\HoboKit.exe"; WorkingDir: "{app}"
