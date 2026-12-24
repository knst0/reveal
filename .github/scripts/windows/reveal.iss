; Inno Setup script for the Reveal Windows installer.
; The release workflow supplies:
;   REVEAL_VERSION  three-part version, e.g. 0.3.2
;   REVEAL_EXE      absolute path to the built reveal.exe
;   REVEAL_DIST     absolute path to the directory the installer is written to

#define Version GetEnv("REVEAL_VERSION")
#define ExePath GetEnv("REVEAL_EXE")
#define DistDir GetEnv("REVEAL_DIST")

#if Version == ""
  #define Version "0.0.0"
#endif

[Setup]
AppId={{8F5E9C1A-4B2D-4E7A-9F3C-1A2B3C4D5E6F}
AppName=Reveal
AppVersion={#Version}
AppPublisher=knst0
AppPublisherURL=https://github.com/knst0/reveal
DefaultDirName={autopf}\Reveal
DefaultGroupName=Reveal
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\reveal.exe
OutputDir={#DistDir}
OutputBaseFilename=reveal-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
ChangesEnvironment=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "addtopath"; Description: "Add Reveal to PATH"; GroupDescription: "Integration:"
Name: "associate"; Description: "Associate with supported formats"; GroupDescription: "Integration:"

[Files]
Source: "{#ExePath}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Reveal"; Filename: "{app}\reveal.exe"
Name: "{group}\{cm:UninstallProgram,Reveal}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Reveal"; Filename: "{app}\reveal.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\Applications\reveal.exe\shell\open\command"; \
  ValueType: string; ValueName: ""; ValueData: """{app}\reveal.exe"" ""%1"""; Flags: uninsdeletekey
Root: HKLM; Subkey: "SYSTEM\CurrentControlSet\Control\Session Manager\Environment"; \
  ValueType: expandsz; ValueName: "Path"; \
  ValueData: "{olddata};{app}"; Tasks: addtopath; \
  Check: NeedsAddPath('{app}')
#include "reveal-associations.iss"

[Run]
Filename: "{app}\reveal.exe"; Description: "{cm:LaunchProgram,Reveal}"; Flags: nowait postinstall skipifsilent

[Code]
const
  EnvKey = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

function NeedsAddPath(Param: string): Boolean;
var
  OrigPath: string;
begin
  if not RegQueryStringValue(HKLM, EnvKey, 'Path', OrigPath) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + ExpandConstant(Param) + ';', ';' + OrigPath + ';') = 0;
end;

// Drop only the entry this installer added, leaving the rest of PATH intact.
procedure RemoveFromPath(Dir: string);
var
  OrigPath: string;
  Needle: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKLM, EnvKey, 'Path', OrigPath) then
    exit;

  Needle := ';' + Dir + ';';
  P := Pos(Needle, ';' + OrigPath + ';');
  if P = 0 then
    exit;

  Delete(OrigPath, P, Length(Dir) + 1);
  if (Length(OrigPath) > 0) and (OrigPath[1] = ';') then
    Delete(OrigPath, 1, 1);

  RegWriteExpandStringValue(HKLM, EnvKey, 'Path', OrigPath);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RemoveFromPath(ExpandConstant('{app}'));
end;
