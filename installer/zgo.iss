; zGo Multi-Architecture Inno Setup Installer Script ($0 Distribution)
; Supports Windows 10/11 x64 and ARM64 + WoW64 32-bit TSF registration
; Pass -DAppVersion=0.1.0 -DStagingDir=dist at compile time (defaults shown below)

#ifndef AppVersion
  #define AppVersion "0.1.1"
#endif
#ifndef StagingDir
  #define StagingDir "..\dist"
#endif

[Setup]
AppId={{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A99}
AppName=zGo — Bộ gõ Tiếng Việt & Dịch thuật Lai
AppVersion={#AppVersion}
AppPublisher=zGo Contributors
AppPublisherURL=https://github.com/magicxlll/zGo
AppSupportURL=https://github.com/magicxlll/zGo/issues
DefaultDirName={autopf}\zGo
DefaultGroupName=zGo
LicenseFile=..\LICENSE
OutputDir={#StagingDir}\installer
OutputBaseFilename=zgo-setup-{#AppVersion}-windows
Compression=lzma2/ultra64
SolidCompression=yes
ArchitecturesAllowed=x64compatible arm64
ArchitecturesInstallIn64BitMode=x64compatible arm64
PrivilegesRequired=admin
DisableProgramGroupPage=yes
CloseApplications=yes
RestartApplications=no
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "autostart"; Description: "Start zGo Host automatically when signing in to Windows"; Flags: checkedonce

[Files]
; Host daemon binary per OS architecture
Source: "{#StagingDir}\x64\zgo-host.exe"; DestDir: "{app}"; DestName: "zgo-host.exe"; Check: IsX64OS; Flags: ignoreversion
Source: "{#StagingDir}\arm64\zgo-host.exe"; DestDir: "{app}"; DestName: "zgo-host.exe"; Check: IsArm64OS; Flags: ignoreversion

; Native & WoW64 TSF COM In-Process DLLs
Source: "{#StagingDir}\x64\zgo_tsf.dll"; DestDir: "{app}\x64"; DestName: "zgo_tsf.dll"; Check: IsX64OS; Flags: ignoreversion
Source: "{#StagingDir}\arm64\zgo_tsf.dll"; DestDir: "{app}\arm64"; DestName: "zgo_tsf.dll"; Check: IsArm64OS; Flags: ignoreversion
Source: "{#StagingDir}\x86\zgo_tsf.dll"; DestDir: "{app}\x86"; DestName: "zgo_tsf.dll"; Flags: ignoreversion

; Helper PowerShell registration scripts & License
Source: "..\scripts\windows\register-zgo-tsf.ps1"; DestDir: "{app}\scripts"; Flags: ignoreversion
Source: "..\scripts\windows\unregister-zgo-tsf.ps1"; DestDir: "{app}\scripts"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "zGoHost"; ValueData: """{app}\zgo-host.exe"" --background"; Tasks: autostart; Flags: uninsdeletevalue

[Run]
; Ensure ALL APPLICATION PACKAGES (S-1-15-2-1) can read & execute TSF DLLs (required by Notepad/Edge/UWP AppContainer)
Filename: "icacls.exe"; Parameters: """{app}"" /grant ""*S-1-15-2-1:(OI)(CI)RX"" /T"; Flags: runhidden waituntilterminated

; Register native COM/TSF profile DLL
Filename: "{sys}\regsvr32.exe"; Parameters: "/s ""{app}\x64\zgo_tsf.dll"""; Check: IsX64OS; Flags: runhidden waituntilterminated
Filename: "{sys}\regsvr32.exe"; Parameters: "/s ""{app}\arm64\zgo_tsf.dll"""; Check: IsArm64OS; Flags: runhidden waituntilterminated

; Register 32-bit WoW64 COM/TSF DLL for 32-bit applications on Windows
Filename: "{syswow64}\regsvr32.exe"; Parameters: "/s ""{app}\x86\zgo_tsf.dll"""; Check: DirExists(ExpandConstant('{syswow64}')); Flags: runhidden waituntilterminated

; Start host daemon in current interactive user session (also activates zGo TSF keyboard cleanly)
Filename: "{app}\zgo-host.exe"; Description: "Launch zGo now"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
Filename: "taskkill.exe"; Parameters: "/F /IM zgo-host.exe"; Flags: runhidden waituntilterminated
Filename: "{sys}\regsvr32.exe"; Parameters: "/u /s ""{app}\x64\zgo_tsf.dll"""; Check: FileExists(ExpandConstant('{app}\x64\zgo_tsf.dll')); Flags: runhidden waituntilterminated
Filename: "{sys}\regsvr32.exe"; Parameters: "/u /s ""{app}\arm64\zgo_tsf.dll"""; Check: FileExists(ExpandConstant('{app}\arm64\zgo_tsf.dll')); Flags: runhidden waituntilterminated
Filename: "{syswow64}\regsvr32.exe"; Parameters: "/u /s ""{app}\x86\zgo_tsf.dll"""; Check: DirExists(ExpandConstant('{syswow64}')) and FileExists(ExpandConstant('{app}\x86\zgo_tsf.dll')); Flags: runhidden waituntilterminated

[Code]
function IsArm64OS: Boolean;
begin
  Result := ProcessorArchitecture = paARM64;
end;

function IsX64OS: Boolean;
begin
  Result := IsWin64 and (not IsArm64OS);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Exec('taskkill.exe', '/F /IM zgo-host.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;
