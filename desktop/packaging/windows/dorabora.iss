; Inno Setup 6 installer script for Dorabora on Windows x64.
; Lightweight desktop installer (no bundled Chromium): registers the SYSTEM background daemon
; + 1-minute watchdog, enforces multi-browser extension policy & Native Messaging Hosts
; (Chrome, Chromium, Brave, Edge), and gates uninstallation on the unlock wait timer.

#ifndef MyAppVersion
  #define MyAppVersion "0.9.7"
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
AppPublisherURL=https://dorabora.cc
AppSupportURL=https://dorabora.cc/uninstall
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
; Native Messaging Host across Chrome, Chromium, Brave, Edge, and Firefox
Root: HKLM; Subkey: "SOFTWARE\Google\Chrome\NativeMessagingHosts\com.dorabora.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.dorabora.daemon.json"; Flags: uninsdeletekey
Root: HKLM; Subkey: "SOFTWARE\Chromium\NativeMessagingHosts\com.dorabora.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.dorabora.daemon.json"; Flags: uninsdeletekey
Root: HKLM; Subkey: "SOFTWARE\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.dorabora.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.dorabora.daemon.json"; Flags: uninsdeletekey
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Edge\NativeMessagingHosts\com.dorabora.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.dorabora.daemon.json"; Flags: uninsdeletekey
Root: HKLM; Subkey: "SOFTWARE\Mozilla\NativeMessagingHosts\com.dorabora.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.dorabora.daemon.firefox.json"; Flags: uninsdeletekey

; Enterprise Policies across Chrome, Chromium, Brave, and Edge
Root: HKLM; Subkey: "SOFTWARE\Policies\Google\Chrome"; ValueType: dword; ValueName: "IncognitoModeAvailability"; ValueData: "1"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Google\Chrome"; ValueType: dword; ValueName: "BrowserGuestModeEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Google\Chrome"; ValueType: dword; ValueName: "BrowserAddPersonEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Google\Chrome\ExtensionInstallForcelist"; ValueType: string; ValueName: "1"; ValueData: "oclcgaodkiogpemoldgomamcodpjjaap;https://dorabora.cc/extension/updates.xml"; Flags: uninsdeletekey

Root: HKLM; Subkey: "SOFTWARE\Policies\Chromium"; ValueType: dword; ValueName: "IncognitoModeAvailability"; ValueData: "1"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Chromium"; ValueType: dword; ValueName: "BrowserGuestModeEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Chromium"; ValueType: dword; ValueName: "BrowserAddPersonEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Chromium\ExtensionInstallForcelist"; ValueType: string; ValueName: "1"; ValueData: "oclcgaodkiogpemoldgomamcodpjjaap;https://dorabora.cc/extension/updates.xml"; Flags: uninsdeletekey

Root: HKLM; Subkey: "SOFTWARE\Policies\BraveSoftware\Brave"; ValueType: dword; ValueName: "IncognitoModeAvailability"; ValueData: "1"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\BraveSoftware\Brave"; ValueType: dword; ValueName: "BrowserGuestModeEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\BraveSoftware\Brave"; ValueType: dword; ValueName: "BrowserAddPersonEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\BraveSoftware\Brave\ExtensionInstallForcelist"; ValueType: string; ValueName: "1"; ValueData: "oclcgaodkiogpemoldgomamcodpjjaap;https://dorabora.cc/extension/updates.xml"; Flags: uninsdeletekey

Root: HKLM; Subkey: "SOFTWARE\Policies\Microsoft\Edge"; ValueType: dword; ValueName: "InPrivateModeAvailability"; ValueData: "1"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Microsoft\Edge"; ValueType: dword; ValueName: "BrowserGuestModeEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Microsoft\Edge"; ValueType: dword; ValueName: "BrowserAddPersonEnabled"; ValueData: "0"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Microsoft\Edge\ExtensionInstallForcelist"; ValueType: string; ValueName: "1"; ValueData: "oclcgaodkiogpemoldgomamcodpjjaap;https://dorabora.cc/extension/updates.xml"; Flags: uninsdeletekey

; Firefox Enterprise Policy (DisablePrivateBrowsing + force-installed signed XPI)
Root: HKLM; Subkey: "SOFTWARE\Policies\Mozilla\Firefox"; ValueType: dword; ValueName: "DisablePrivateBrowsing"; ValueData: "1"; Flags: uninsdeletevalue
Root: HKLM; Subkey: "SOFTWARE\Policies\Mozilla\Firefox"; ValueType: multisz; ValueName: "ExtensionSettings"; ValueData: "{{""dorabora@dorabora.cc"":{{""installation_mode"":""force_installed"",""install_url"":""https://addons.mozilla.org/firefox/downloads/latest/dorabora/latest.xpi""}}}}"; Flags: uninsdeletevalue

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
  { Stop existing SYSTEM tasks & daemon and restore Admin write ACLs on app files so legitimate upgrades succeed cleanly (ProgramData state stays untouched). }
  Exec('schtasks.exe', '/End /TN "DoraboraWatchdog"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('schtasks.exe', '/Delete /TN "DoraboraWatchdog" /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('schtasks.exe', '/End /TN "DoraboraDaemon"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/IM dorabora_daemon.exe /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('icacls.exe', '"' + ExpandConstant('{app}') + '" /grant "*S-1-5-32-544:(OI)(CI)F" /T /C /Q', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('attrib.exe', '-R "' + ExpandConstant('{app}\*') + '" /S', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;

function InitializeUninstall(): Boolean;
var
  StatePath: String;
  CheckCmd: String;
  ResultCode: Integer;
begin
  StatePath := ExpandConstant('{commonappdata}\Dorabora\state.json');
  if FileExists(StatePath) then
  begin
    { Always inspect state.json directly (never trust a bare touchable flag file) and fail closed on error. }
    CheckCmd := '-NoProfile -NonInteractive -Command "try { $p = Join-Path $env:ProgramData ''Dorabora\state.json''; $s = Get-Content -Raw $p | ConvertFrom-Json; $d = [int]($s.delay_minutes); $ld = 0; if ($s.list_delays) { foreach ($pr in $s.list_delays.PSObject.Properties) { if ([int]$pr.Value -gt $ld) { $ld = [int]$pr.Value } } }; if (([Math]::Max($d, $ld) -gt 0) -and (-not $s.uninstall_authorized)) { exit 1 } else { exit 0 } } catch { exit 1 }"';
    if (not Exec('powershell.exe', CheckCmd, '', SW_HIDE, ewWaitUntilTerminated, ResultCode)) or (ResultCode <> 0) then
    begin
      SuppressibleMsgBox(
        'Dorabora uninstallation is locked until your configured unlock wait time completes.' + #13#10 + #13#10 +
        'Open Dorabora -> Settings -> Uninstall Dorabora to start your countdown, then run uninstall once the timer reaches zero.',
        mbCriticalError,
        MB_OK,
        IDOK
      );
      Result := False;
      Exit;
    end;
  end;
  Result := True;
end;
