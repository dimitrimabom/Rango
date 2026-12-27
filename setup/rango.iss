; Installateur de Rango (Inno Setup 6.7) : lancer setup/construire.sh
#define V GetVersionNumbersString("..\target\release\rango.exe")
#define AppVersion Copy(V, 1, RPos(".", V) - 1)

#ifndef Bits
  #define Bits ""
#endif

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
; sans rien préciser, un seul installateur pour tous : il choisit la version 64 ou 32 bits.  /DBits=64 ou /DBits=32 : une seule version, plus légère
#if Bits == "64"
ArchitecturesAllowed=x64compatible
#else
ArchitecturesAllowed=x86compatible
#endif
#if Bits != "32"
ArchitecturesInstallIn64BitMode=x64compatible
#endif
MinVersion=10.0.17763
OutputDir=Output
OutputBaseFilename=Rango-Setup{#Bits == "" ? "" : "-" + Bits + "bits"}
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
; la langue de Windows, sans poser la question ; l’anglais si ce n’est pas le français
ShowLanguageDialog=no
WizardStyle=modern hidebevels
WizardImageFile=images\cote.png
WizardSmallImageFile=images\logo.png

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"

[Messages]
french.WelcomeLabel1=Bienvenue dans Rango
french.WelcomeLabel2=Ce programme installe Rango {#AppVersion}, qui montre ce qui remplit votre disque, le nettoie et range vos fichiers.%n%nTout est compris : rien d'autre à installer. Rango ne modifie rien sans votre accord.
french.FinishedHeadingLabel=Rango est prêt
french.FinishedLabel=Rango est installé et se trouve dans le menu Démarrer.
french.ClickFinish=
english.WelcomeLabel1=Welcome to Rango
english.WelcomeLabel2=This will install Rango {#AppVersion}, which shows what fills your disk, cleans it and tidies your files.%n%nEverything is included: nothing else to install. Rango changes nothing without your approval.
english.FinishedHeadingLabel=Rango is ready
english.FinishedLabel=Rango is installed. You can find it in the Start menu.
english.ClickFinish=

[CustomMessages]
french.About=Nettoyer et ranger cet ordinateur
english.About=Clean and tidy this computer

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"

[Files]
#if Bits != "32"
Source: "..\target\release\rango.exe"; DestDir: "{app}"; Flags: ignoreversion; Check: Is64BitInstallMode
#endif
#if Bits != "64"
Source: "..\target\i686-pc-windows-msvc\release\rango.exe"; DestDir: "{app}"; Flags: ignoreversion solidbreak; Check: not Is64BitInstallMode
#endif
Source: "..\LICENSE"; DestDir: "{app}\licenses"; DestName: "Rango.txt"; Flags: ignoreversion
Source: "..\ui\fonts\OFL.txt"; DestDir: "{app}\licenses"; DestName: "Schibsted Grotesk.txt"; Flags: ignoreversion
Source: "..\vendor\femtovg\LICENSE-MIT"; DestDir: "{app}\licenses"; DestName: "femtovg.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Rango"; Filename: "{app}\rango.exe"; Comment: "{cm:About}"
Name: "{autodesktop}\Rango"; Filename: "{app}\rango.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rango.exe"; Description: "{cm:LaunchProgram,Rango}"; Flags: nowait postinstall skipifsilent

; l'index se refait tout seul ; les réglages et l'historique restent, pour pouvoir encore retrouver ce qui a été déplacé
[UninstallDelete]
Type: files; Name: "{localappdata}\Rango\disque.bin"
