; Inno Setup 6.3+ script for the installable build of Sidebar PDF.
;
; Build it with scripts\package.ps1, which compiles the release executable and passes the
; values below to ISCC. To compile by hand from the repository root:
;   ISCC /DAppVersion=0.1.0 /DSourceExe=target\release\sidebar-pdf.exe installer\sidebar-pdf.iss
;
; The installer:
;   - installs per user (no admin prompt) or for all users (choice offered at start),
;   - updates an existing installation in place or replaces it with a fresh copy,
;   - optionally creates a desktop shortcut and makes Sidebar PDF the .pdf handler,
;   - registers an uninstaller in Settings > Apps, which can also remove the saved workspace.
; Silent update: "Sidebar-PDF-Setup-x.y.z.exe /VERYSILENT /SUPPRESSMSGBOXES".

#define AppName "Sidebar PDF"
#define AppExe "Sidebar PDF.exe"
#define ProgId "SidebarPDF.Document"
; Never change this GUID: Setup uses it to find and update earlier installations.
#define AppGuid "6F3C2A9E-8B4D-4E71-9C5A-2D7B1E0F4A63"

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
; Windows version resources need a purely numeric version (no "-beta" suffix).
#ifndef NumericVersion
  #define NumericVersion AppVersion
#endif
#ifndef SourceExe
  #define SourceExe "..\target\release\sidebar-pdf.exe"
#endif

[Setup]
AppId={{{#AppGuid}}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppName}
VersionInfoVersion={#NumericVersion}
VersionInfoProductVersion={#NumericVersion}
VersionInfoDescription={#AppName} Setup
DefaultDirName={autopf}\{#AppName}
DisableDirPage=no
DisableProgramGroupPage=yes
; Per-user by default; the first screen lets the user switch to an all-users install.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=Sidebar-PDF-Setup-{#AppVersion}
#ifdef SetupIcon
SetupIconFile={#SetupIcon}
#endif
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; Close a running copy (Restart Manager) before replacing or removing the executable.
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
SetupMutex=SidebarPDFSetup_{#AppGuid}

[Tasks]
Name: desktopicon; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"
Name: fileassoc; Description: "Open .&pdf files with {#AppName} by default"; GroupDescription: "File association:"

[InstallDelete]
; An update with the desktop shortcut unticked removes the one an earlier install created.
Type: files; Name: "{autodesktop}\{#AppName}.lnk"; Tasks: not desktopicon

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; ProgID used for .pdf files. Always registered so "Open with" lists Sidebar PDF.
Root: HKA; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueName: ""; ValueData: "PDF Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"",0"
Root: HKA; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\.pdf\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\SupportedTypes"; ValueType: string; ValueName: ".pdf"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""
; Lists Sidebar PDF in Settings > Apps > Default apps.
Root: HKA; Subkey: "Software\{#AppName}"; Flags: uninsdeletekeyifempty
Root: HKA; Subkey: "Software\{#AppName}\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\{#AppName}\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Read and annotate PDF files in tabs."
Root: HKA; Subkey: "Software\{#AppName}\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\{#AppExe}"",0"
Root: HKA; Subkey: "Software\{#AppName}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pdf"; ValueData: "{#ProgId}"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#AppName}"; ValueData: "Software\{#AppName}\Capabilities"; Flags: uninsdeletevalue
; Class default for .pdf. Windows applies it unless the user already picked another app,
; in which case Setup opens Default apps so the user can confirm (see CurStepChanged).
; It is removed on uninstall only while it still points at Sidebar PDF (see [Code]).
Root: HKA; Subkey: "Software\Classes\.pdf"; ValueType: string; ValueName: ""; ValueData: "{#ProgId}"; Tasks: fileassoc

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#AppGuid}}_is1';
  PdfClassKey = 'Software\Classes\.pdf';
  UserChoiceKey = 'Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.pdf\';

var
  ExistingPage: TInputOptionWizardPage;
  PrevVersion, PrevDir, PrevUninstaller: String;

{ Splits the next dot-separated number off S. }
function NextVersionPart(var S: String): Integer;
var
  P: Integer;
  Part: String;
begin
  P := Pos('.', S);
  if P = 0 then begin
    Part := S;
    S := '';
  end else begin
    Part := Copy(S, 1, P - 1);
    S := Copy(S, P + 1, Length(S));
  end;
  P := Pos('-', Part);
  if P > 0 then
    Part := Copy(Part, 1, P - 1);
  Result := StrToIntDef(Part, 0);
end;

{ Returns <0, 0, or >0 as version A is older than, equal to, or newer than B. }
function CompareVersions(A, B: String): Integer;
begin
  Result := 0;
  while (Result = 0) and ((A <> '') or (B <> '')) do
    Result := NextVersionPart(A) - NextVersionPart(B);
end;

function IsUpdating: Boolean;
begin
  Result := (ExistingPage <> nil) and ExistingPage.Values[0];
end;

procedure InitializeWizard;
var
  Note: String;
begin
  { HKA is HKCU for a per-user install and HKLM for an all-users install. }
  if not RegQueryStringValue(HKA, UninstallKey, 'UninstallString', PrevUninstaller) then
    exit;
  RegQueryStringValue(HKA, UninstallKey, 'DisplayVersion', PrevVersion);
  RegQueryStringValue(HKA, UninstallKey, 'InstallLocation', PrevDir);
  PrevDir := RemoveBackslashUnlessRoot(PrevDir);

  Note := 'Version ' + PrevVersion + ' is installed in:' + #13#10 + PrevDir + #13#10#13#10;
  if CompareVersions(PrevVersion, '{#AppVersion}') > 0 then
    Note := Note + 'Warning: the installed version is newer than this one ({#AppVersion}).' + #13#10#13#10;
  Note := Note +
    'Leave the box ticked to update that installation in place. Your tabs, settings, and ' +
    'unsaved annotations are kept.' + #13#10#13#10 +
    'Untick it to remove the old copy first and choose where to install a fresh one. ' +
    'Your saved workspace is kept either way.';

  ExistingPage := CreateInputOptionPage(wpWelcome,
    'Existing installation found',
    '{#AppName} ' + PrevVersion + ' is already installed on this computer.',
    Note, False, False);
  ExistingPage.Add('&Update the existing installation');
  ExistingPage.Values[0] := True;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  { An update keeps the existing folder, so there is nothing to choose. }
  Result := (PageID = wpSelectDir) and IsUpdating;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (ExistingPage <> nil) and (CurPageID = ExistingPage.ID) then begin
    if IsUpdating then begin
      if CompareVersions(PrevVersion, '{#AppVersion}') > 0 then
        Result := MsgBox('This replaces {#AppName} ' + PrevVersion +
          ' with the older version {#AppVersion}. Continue?',
          mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
      if Result and (PrevDir <> '') then
        WizardForm.DirEdit.Text := PrevDir;
    end;
  end;
end;

{ Runs the earlier uninstaller silently when the user chose a fresh install. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  if (PrevUninstaller = '') or (ExistingPage = nil) or IsUpdating then
    exit;
  if not Exec(RemoveQuotes(PrevUninstaller), '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART',
      '', SW_HIDE, ewWaitUntilTerminated, Code) then
    Result := 'The previous version could not be removed: ' + SysErrorMessage(Code)
  else if Code <> 0 then
    Result := 'The previous version could not be removed (exit code ' + IntToStr(Code) +
      '). Close {#AppName} and try again.';
end;

function PdfClassIsOurs: Boolean;
var
  Value: String;
begin
  Result := RegQueryStringValue(HKA, PdfClassKey, '', Value) and (Value = '{#ProgId}');
end;

{ True when Windows already opens .pdf with Sidebar PDF for the current user. }
function UserChoiceIsOurs: Boolean;
var
  Value: String;
begin
  Result :=
    (RegQueryStringValue(HKCU, UserChoiceKey + 'UserChoiceLatest', 'ProgId', Value) and
      (Value = '{#ProgId}')) or
    (RegQueryStringValue(HKCU, UserChoiceKey + 'UserChoice', 'ProgId', Value) and
      (Value = '{#ProgId}'));
end;

function UserChoiceIsSet: Boolean;
begin
  Result := RegKeyExists(HKCU, UserChoiceKey + 'UserChoiceLatest') or
    RegKeyExists(HKCU, UserChoiceKey + 'UserChoice');
end;

procedure OpenDefaultApps;
var
  Uri: String;
  Code: Integer;
begin
  if IsAdminInstallMode then
    Uri := 'ms-settings:defaultapps?registeredAppMachine=Sidebar%20PDF'
  else
    Uri := 'ms-settings:defaultapps?registeredAppUser=Sidebar%20PDF';
  ShellExecAsOriginalUser('open', Uri, '', '', SW_SHOWNORMAL, ewNoWait, Code);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then begin
    { An update with the association unticked hands .pdf back to Windows. }
    if not WizardIsTaskSelected('fileassoc') and PdfClassIsOurs then
      RegDeleteValue(HKA, PdfClassKey, '');
  end else if CurStep = ssDone then begin
    { Windows protects a default the user already chose; only the user can change it. }
    if WizardIsTaskSelected('fileassoc') and not WizardSilent and UserChoiceIsSet and
        not UserChoiceIsOurs then
      if MsgBox('Windows asks you to confirm a new default PDF app.' + #13#10#13#10 +
          'Open Default apps now and choose {#AppName} for .pdf?',
          mbConfirmation, MB_YESNO) = IDYES then
        OpenDefaultApps;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep = usUninstall then begin
    if PdfClassIsOurs then
      RegDeleteValue(HKA, PdfClassKey, '');
  end else if CurUninstallStep = usPostUninstall then begin
    { Matches the workspace location in src/worker.rs (directories::ProjectDirs). }
    DataDir := ExpandConstant('{localappdata}\{#AppName}');
    if not UninstallSilent and DirExists(DataDir) then
      if MsgBox('Also delete your saved workspace?' + #13#10#13#10 +
          'This removes open tabs, groups, reading positions, settings, and annotations ' +
          'that were never saved into a PDF. Your PDF files are not touched.' + #13#10#13#10 +
          DataDir, mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(DataDir, True, True, True);
  end;
end;
