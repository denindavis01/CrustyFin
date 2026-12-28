; Builds the Windows installer with Inno Setup 6.7 or later:
;   ISCC.exe /DVersion=1.2.3 /DFiles=<folder with CrustyFin.exe and the player> /O<output folder> crustyfin.iss
; It installs for one user and never asks for an administrator, because CrustyFin replaces its own
; CrustyFin.exe when it updates itself, and it couldn't in Program Files.

#ifndef Version
  #error Pass the version with /DVersion=1.2.3
#endif
#ifndef Files
  #error Pass the folder to install from with /DFiles=...
#endif

[Setup]
; Never change AppId: Windows, winget and later versions find the installed app by it.
AppId={{819ED456-3D4D-42C1-8382-E53EC40ED5C9}
AppName=CrustyFin
AppVersion={#Version}
AppVerName=CrustyFin
AppPublisher=denindavis01
AppPublisherURL=https://github.com/denindavis01/CrustyFin
AppSupportURL=https://github.com/denindavis01/CrustyFin/issues
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\CrustyFin
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputBaseFilename=CrustyFin-windows-x86_64-setup
SetupIconFile=..\..\assets\icon.ico
UninstallDisplayIcon={app}\CrustyFin.exe
WizardStyle=modern
; Uses the language of Windows, and asks only when it is none of those below.
ShowLanguageDialog=auto
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "pt_br"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
; Without "ignoreversion", an older installer keeps a newer CrustyFin.exe. The app may have updated
; itself since, and winget must not take it back.
Source: "{#Files}\CrustyFin.exe"; DestDir: "{app}"; Flags: replacesameversion
Source: "{#Files}\mpv.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\.libmpv-version"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\vulkan-1.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{userprograms}\CrustyFin"; Filename: "{app}\CrustyFin.exe"
Name: "{userdesktop}\CrustyFin"; Filename: "{app}\CrustyFin.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\CrustyFin.exe"; Description: "{cm:LaunchProgram,CrustyFin}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Left by the app's own updater until CrustyFin starts again.
Type: files; Name: "{app}\CrustyFin.exe.old"
