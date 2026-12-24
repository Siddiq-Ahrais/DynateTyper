[Setup]
AppId={{BF68248E-8029-4931-AB99-C7D09917D69F}
AppName=DynateTyper
AppVersion=0.3.0
AppPublisher=Ahmad Raisul Siddiq
AppPublisherURL=https://github.com/Siddiq-Ahrais/DynateTyper
DefaultDirName={autopf}\DynateTyper
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.18362
SetupIconFile=..\assets\icons\icon.ico
UninstallDisplayIcon={app}\dynatetyper.exe
OutputDir=Output
OutputBaseFilename=DynateTyper-0.3.0-windows-x64-setup
Compression=lzma2/max
SolidCompression=yes

[Files]
; The application owns its roaming configuration and local logs.
Source: "..\target\release\dynatetyper.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\DynateTyper"; Filename: "{app}\dynatetyper.exe"

[Run]
Filename: "{app}\dynatetyper.exe"; Description: "Launch DynateTyper"; Flags: nowait postinstall skipifsilent unchecked
