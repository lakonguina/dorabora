; Inno Setup 6 installer script for Dorabora on Windows x64.
; Registers the SYSTEM background daemon + 1-minute watchdog, enforces Chromium
; Native Messaging & extension policy, and gates uninstallation on the unlock timer.

#ifndef MyAppVersion
  #define MyAppVersion "0.9.0"
#endif
#ifndef StageDir
  #define StageDir "stage"
#endif
#ifndef OutDir
  #define OutDir "..\..\release"
#endif

[Setup]
AppId={{D08AB08A-4382-49D0-9A11-D08AB08A0001}
AppName=Dorabora
AppVersion={#MyAppVersion}
AppPublisher=Dorabora
AppPublisherURL=https://dorabora.web.app
AppSupportURL=https://dorabora.web.app/uninstall
DefaultDirName={autopf}\Dorabora
DefaultGroupName=Dorabora
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputDir={#OutDir}
OutputBaseFilename=Dorabora_Setup_{#MyAppVersion}_windows_x64
SetupIconFile={#StageDir}\dorabora.ico
UninstallDisplayIcon={app}\Dorabora.exe
Compression=lzma2/fast
SolidCompression=no
WizardStyle=modern
CloseApplications=force

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs overwritereadonly

[Icons]
Name: "{autoprograms}\Dorabora"; Filename: "{app}\Dorabora.exe"; IconFilename: "{app}\dorabora.ico"
Name: "{autodesktop}\Dorabora"; Filename: "{app}\Dorabora.exe"; IconFilename: "{app}\dorabora.ico"

[Registry]
Root: HKLM; Subkey: "SOFTWARE\Chromium\NativeMessagingHosts\com.dorabora.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.dorabora.daemon.json"; Flags: uninsdeletekey
Root: HKLM; Subkey: "SOFTWARE\Google\Chrome\NativeMessagingHosts\com.dorabora.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.dorabora.daemon.json"; Flags: uninsdeletekey
Root: HKLM; Subkey: "SOFTWARE\Policies\Chromium"; ValueType: dword; ValueName: "IncognitoModeAvailability"; ValueData: "1"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Chromium"; ValueType: dword; ValueName: "BrowserGuestModeEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Chromium"; ValueType: dword; ValueName: "BrowserAddPersonEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Chromium"; ValueType: dword; ValueName: "NTPFooterExtensionAttributionEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Chromium"; ValueType: dword; ValueName: "NTPFooterManagementNoticeEnabled"; ValueData: "0"; Flags: uninsdeletevalue

[Run]
Filename: "powershell.exe"; Parameters: "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File ""{app}\install-service.ps1"""; Flags: runhidden waituntilterminated
Filename: "{app}\Dorabora.exe"; Description: "Launch Dorabora"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "powershell.exe"; Parameters: "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File ""{app}\uninstall-service.ps1"""; Flags: runhidden waituntilterminated; RunOnceId: "RemoveDoraboraService"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  { Stop existing SYSTEM tasks & daemon and clear Read-Only attributes so legitimate upgrades succeed cleanly. }
  Exec('schtasks.exe', '/End /TN "DoraboraWatchdog"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('schtasks.exe', '/Delete /TN "DoraboraWatchdog" /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('schtasks.exe', '/End /TN "DoraboraDaemon"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/IM dorabora_daemon.exe /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('attrib.exe', '-R "' + ExpandConstant('{app}\*') + '" /S', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;

function InitializeUninstall(): Boolean;
var
  StatePath: String;
  FlagPath: String;
begin
  StatePath := ExpandConstant('{commonappdata}\Dorabora\state.json');
  FlagPath := ExpandConstant('{commonappdata}\Dorabora\uninstall_authorized');
  if FileExists(StatePath) and (not FileExists(FlagPath)) then
  begin
    SuppressibleMsgBox(
      'Dorabora uninstallation is locked until your configured unlock wait time completes.' + #13#10 + #13#10 +
      'Open Dorabora -> Blocking -> Settings -> Uninstall Dorabora to start your countdown, then run uninstall once the timer reaches zero.',
      mbCriticalError,
      MB_OK,
      IDOK
    );
    Result := False;
    Exit;
  end;
  Result := True;
end;
