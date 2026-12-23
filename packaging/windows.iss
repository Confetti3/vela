; The Windows installer. packaging/windows.ps1 runs it with Inno Setup 6.
; It installs for one person, so Windows does not ask for an administrator.
; Settings, playlists and sign-ins are in %LOCALAPPDATA%\Vela and stay there
; when Vela is updated or removed.

[Setup]
AppId={{6B1B7E0B-3C1D-4C43-9E0F-6A4F2C9D51E7}
AppName=Vela
AppVersion={#Version}
AppVerName=Vela {#Version}
AppPublisher=Confetti3
AppPublisherURL=https://velakelpie.com
VersionInfoVersion={#Version}
DefaultDirName={autopf}\Vela
DisableProgramGroupPage=yes
DisableDirPage=no
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
SourceDir=..
OutputDir=target\packages
OutputBaseFilename=Vela-windows
SetupIconFile=assets\icon\vela.ico
UninstallDisplayIcon={app}\vela.exe
UninstallDisplayName=Vela
WizardStyle=modern dynamic
WizardImageFile=assets\icon\setup.png
WizardSmallImageFile=assets\icon\vela.png
Compression=lzma2/ultra64
SolidCompression=yes
CloseApplications=yes
; Programs started from here would inherit it, and yt-dlp stops at any folder
; link on the path then. There are no higher rights here for it to guard.
RedirectionGuard=no
#ifdef Signed
SignTool=sign
#endif

[Messages]
WelcomeLabel2=This puts [name/ver] on your computer. It takes about 20 MB.
FinishedLabel=Vela is installed. Songs from YouTube also need the free program yt-dlp; Settings in Vela has a link to it.

[Tasks]
Name: desktop; Description: "Put a shortcut on the desktop"; Flags: unchecked

[Files]
Source: "target\release\vela.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "vendor\projectM-4.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}\licenses"; DestName: "Vela.txt"; Flags: ignoreversion
Source: "docs\libraries.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "vendor\projectM-*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Vela"; Filename: "{app}\vela.exe"
Name: "{autodesktop}\Vela"; Filename: "{app}\vela.exe"; Tasks: desktop

[Run]
; Through Explorer, so Vela takes on nothing from the installer, nor from an
; older Vela that started it.
Filename: "{win}\explorer.exe"; Parameters: """{app}\vela.exe"""; Description: "Start Vela"; Flags: nowait postinstall skipifsilent
; Vela asks for this when it updates itself.
Filename: "{win}\explorer.exe"; Parameters: """{app}\vela.exe"""; Flags: nowait; Check: Relaunch

[Code]
function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;
