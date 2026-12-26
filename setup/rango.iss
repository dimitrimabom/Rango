; Installateur de Rango (Inno Setup 6.7) : lancer setup/construire.sh
#define V GetVersionNumbersString("..\target\release\rango.exe")
#define AppVersion Copy(V, 1, RPos(".", V) - 1)

[Setup]
; propre à Rango, à ne jamais changer : c'est lui qui fait qu'une mise à jour remplace l'ancienne version
AppId={{9B7C2E14-53D8-4C0A-9E61-7A2F4D18C3B5}
AppName=Rango
AppVersion={#AppVersion}
AppVerName=Rango {#AppVersion}
AppCopyright=altplus
AppPublisher=altplus
AppPublisherURL=https://www.altplus.dev/
AppSupportURL=https://github.com/dimitrimabom/Rango/issues
VersionInfoVersion={#V}
VersionInfoDescription=Installation de Rango
DefaultDirName={autopf}\Rango
PrivilegesRequired=lowest
; un seul installateur : il pose la version 64 bits, ou la 32 bits si Windows est en 32 bits
ArchitecturesAllowed=x86compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=Output
OutputBaseFilename=Rango-Setup
SetupIconFile=..\Rango.ico
UninstallDisplayIcon={app}\rango.exe
UninstallDisplayName=Rango
Compression=lzma2/ultra64
SolidCompression=yes
CloseApplications=yes
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableWelcomePage=no
DisableReadyPage=yes
WizardStyle=modern hidebevels
WizardImageFile=images\cote.png
WizardSmallImageFile=images\logo.png

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"

[Messages]
WelcomeLabel1=Bienvenue dans Rango
WelcomeLabel2=Ce programme installe Rango {#AppVersion}, qui montre ce qui remplit votre disque, le nettoie et range vos fichiers.%n%nTout est compris : rien d'autre à installer. Rango ne modifie rien sans votre accord.
FinishedHeadingLabel=Rango est prêt
FinishedLabel=Rango est installé et se trouve dans le menu Démarrer.
ClickFinish=

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "..\target\release\rango.exe"; DestDir: "{app}"; Flags: ignoreversion; Check: Is64BitInstallMode
Source: "..\target\i686-pc-windows-msvc\release\rango.exe"; DestDir: "{app}"; Flags: ignoreversion solidbreak; Check: not Is64BitInstallMode
Source: "..\LICENSE"; DestDir: "{app}\licenses"; DestName: "Rango.txt"; Flags: ignoreversion
Source: "..\ui\fonts\OFL.txt"; DestDir: "{app}\licenses"; DestName: "Schibsted Grotesk.txt"; Flags: ignoreversion
Source: "..\vendor\femtovg\LICENSE-MIT"; DestDir: "{app}\licenses"; DestName: "femtovg.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Rango"; Filename: "{app}\rango.exe"; Comment: "Nettoyer et ranger cet ordinateur"
Name: "{autodesktop}\Rango"; Filename: "{app}\rango.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rango.exe"; Description: "{cm:LaunchProgram,Rango}"; Flags: nowait postinstall skipifsilent

; l'index se refait tout seul ; les réglages et l'historique restent, pour pouvoir encore retrouver ce qui a été déplacé
[UninstallDelete]
Type: files; Name: "{localappdata}\Rango\disque.bin"
