$ErrorActionPreference = 'Stop'

$RootDir = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$CargoToml = Get-Content (Join-Path $RootDir 'desktop\daemon\Cargo.toml') -Raw
if ($CargoToml -notmatch 'version\s*=\s*"([^"]+)"') {
  throw 'Could not read version from desktop/daemon/Cargo.toml'
}
$Version = $Matches[1]

$OutDir = Join-Path $RootDir 'desktop\release'
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Get-ChildItem -Path $OutDir -Filter '*_windows_x64*' -ErrorAction SilentlyContinue | Remove-Item -Force

$CacheDir = Join-Path $env:USERPROFILE '.cache\dorabora\chromium-win'
$ChromeSrc = Join-Path $CacheDir 'chrome-win'

if (-not (Test-Path (Join-Path $ChromeSrc 'chrome.exe'))) {
  Write-Host '==> Downloading official Pure Chromium Win_x64 snapshot...'
  New-Item -ItemType Directory -Force -Path $CacheDir | Out-Null
  $Rev = (Invoke-RestMethod -Uri 'https://www.googleapis.com/download/storage/v1/b/chromium-browser-snapshots/o/Win_x64%2FLAST_CHANGE?alt=media').ToString().Trim()
  $ZipPath = Join-Path $CacheDir "chrome-win-$Rev.zip"
  curl.exe -fL --retry 3 "https://www.googleapis.com/download/storage/v1/b/chromium-browser-snapshots/o/Win_x64%2F$Rev%2Fchrome-win.zip?alt=media" -o $ZipPath
  if (Test-Path $ChromeSrc) { Remove-Item -Recurse -Force $ChromeSrc }
  Expand-Archive -Path $ZipPath -DestinationPath $CacheDir -Force
  Remove-Item -Force $ZipPath
}

Write-Host '==> Building Rust release binaries (dorabora_daemon, dorabora_nmh, dorabora_launcher)...'
cargo build --release --manifest-path (Join-Path $RootDir 'Cargo.toml') -p dorabora_daemon --bins

Write-Host '==> Building shared Lit Material 3 UI & MV3 extension...'
Push-Location (Join-Path $RootDir 'ui')
pnpm install --frozen-lockfile
pnpm run build
if ($LASTEXITCODE -ne 0) {
  throw "UI build failed with exit code $LASTEXITCODE"
}
Pop-Location
Get-ChildItem -Path (Join-Path $RootDir 'ui\dist') -Recurse -Filter '*.map' -ErrorAction SilentlyContinue | Remove-Item -Force

Write-Host '==> Compiling shared WebExtension cosmetics rules...'
python (Join-Path $RootDir 'scripts\compile-cosmetics.py')
if ($LASTEXITCODE -ne 0) {
  throw "compile-cosmetics.py failed with exit code $LASTEXITCODE"
}

$ExtDir = Join-Path $RootDir 'desktop\extension'
$ExtUiDir = Join-Path $ExtDir 'ui'
if (Test-Path $ExtUiDir) { Remove-Item -Recurse -Force $ExtUiDir }
Copy-Item -Recurse -Force (Join-Path $RootDir 'ui\dist') $ExtUiDir
Copy-Item -Force (Join-Path $ExtUiDir 'index.html') (Join-Path $ExtUiDir 'newtab.html')
$ExtIcons = Join-Path $ExtDir 'icons'
New-Item -ItemType Directory -Force -Path $ExtIcons | Out-Null
foreach ($sz in @(16, 48, 128)) {
  Copy-Item -Force (Join-Path $RootDir "desktop\chromium\icons\icon-$sz.png") (Join-Path $ExtIcons "icon-$sz.png")
}

$WorkDir = Join-Path ([System.IO.Path]::GetTempPath()) ("dorabora-win-" + [Guid]::NewGuid().ToString('N'))
$StageDir = Join-Path $WorkDir 'stage'
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir 'resources\chromium') | Out-Null

try {
  Copy-Item -Recurse -Force $ChromeSrc (Join-Path $StageDir 'chromium')
  Copy-Item -Recurse -Force $ExtDir (Join-Path $StageDir 'resources\extension')
  Get-ChildItem -Path (Join-Path $StageDir 'resources\extension') -Filter '*.test.mjs' -ErrorAction SilentlyContinue | Remove-Item -Force
  Copy-Item -Recurse -Force (Join-Path $RootDir 'desktop\chromium\theme') (Join-Path $StageDir 'resources\chromium\theme')
  Remove-Item -Force (Join-Path $StageDir 'resources\chromium\theme\Cached Theme.pak') -ErrorAction SilentlyContinue

  Copy-Item -Force (Join-Path $RootDir 'target\release\dorabora_daemon.exe') (Join-Path $StageDir 'dorabora_daemon.exe')
  Copy-Item -Force (Join-Path $RootDir 'target\release\dorabora_nmh.exe') (Join-Path $StageDir 'dorabora_nmh.exe')
  Copy-Item -Force (Join-Path $RootDir 'target\release\dorabora_launcher.exe') (Join-Path $StageDir 'Dorabora.exe')
  Copy-Item -Force (Join-Path $RootDir 'desktop\chromium\icons\dorabora.ico') (Join-Path $StageDir 'dorabora.ico')

  @'
$ErrorActionPreference = 'Stop'
$Here = Split-Path -Parent $MyInvocation.MyCommand.Path
$DataDir = Join-Path $env:ProgramData 'Dorabora'
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
# Lock C:\ProgramData\Dorabora strictly to NT AUTHORITY\SYSTEM and BUILTIN\Administrators
icacls.exe $DataDir /inheritance:r /grant "*S-1-5-18:(OI)(CI)F" "*S-1-5-32-544:(OI)(CI)F" | Out-Null

# Clear any stale uninstall_authorized flag from a prior install
$FlagFile = Join-Path $DataDir 'uninstall_authorized'
if (Test-Path $FlagFile) { Remove-Item -Force $FlagFile -ErrorAction SilentlyContinue }

$ManifestPath = Join-Path $Here 'com.dorabora.daemon.json'
if (Test-Path $ManifestPath) { attrib.exe -R $ManifestPath | Out-Null }
$NmhPath = (Join-Path $Here 'dorabora_nmh.exe').Replace('\', '\\')
$Manifest = @"
{
  "name": "com.dorabora.daemon",
  "description": "Dorabora system blocking daemon bridge",
  "path": "$NmhPath",
  "type": "stdio",
  "allowed_origins": [
    "chrome-extension://oclcgaodkiogpemoldgomamcodpjjaap/"
  ]
}
"@
[System.IO.File]::WriteAllText($ManifestPath, $Manifest, [System.Text.UTF8Encoding]::new($false))

foreach ($RegKey in @(
  'HKLM\SOFTWARE\Chromium\NativeMessagingHosts\com.dorabora.daemon',
  'HKLM\SOFTWARE\Google\Chrome\NativeMessagingHosts\com.dorabora.daemon'
)) {
  reg.exe add $RegKey /ve /t REG_SZ /d $ManifestPath /f | Out-Null
}

$Runner = Join-Path $Here 'run-daemon.cmd'
if (Test-Path $Runner) { attrib.exe -R $Runner | Out-Null }
$CmdBody = "@echo off`r`nset DORABORA_DRY_RUN=0`r`nset DORABORA_PROXY_LISTEN=127.0.0.1:0`r`nset DORABORA_STATE_PATH=%ProgramData%\Dorabora\state.json`r`nset DORABORA_HOSTS_PATH=%SystemRoot%\System32\drivers\etc\hosts`r`n`"$Here\dorabora_daemon.exe`"`r`n"
[System.IO.File]::WriteAllText($Runner, $CmdBody, [System.Text.UTF8Encoding]::new($false))

$Principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
$Settings = New-ScheduledTaskSettingsSet `
  -AllowStartIfOnBatteries `
  -DontStopIfGoingOnBatteries `
  -ExecutionTimeLimit ([TimeSpan]::Zero) `
  -MultipleInstances IgnoreNew `
  -RestartCount 999 `
  -RestartInterval (New-TimeSpan -Minutes 1)

$DaemonAction = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument "/C `"$Runner`"" -WorkingDirectory $Here
$DaemonTrigger = New-ScheduledTaskTrigger -AtStartup
Register-ScheduledTask -TaskName 'DoraboraDaemon' -Action $DaemonAction -Trigger $DaemonTrigger -Principal $Principal -Settings $Settings -Force | Out-Null

$WatchAction = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument '-NoProfile -WindowStyle Hidden -Command "if (-not (Get-Process -Name dorabora_daemon -ErrorAction SilentlyContinue)) { Start-ScheduledTask -TaskName DoraboraDaemon }"'
$WatchTrigger = New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes 1) -RepetitionDuration (New-TimeSpan -Days 3650)
Register-ScheduledTask -TaskName 'DoraboraWatchdog' -Action $WatchAction -Trigger $WatchTrigger -Principal $Principal -Settings $Settings -Force | Out-Null

Start-ScheduledTask -TaskName 'DoraboraDaemon'
'@ | Set-Content -Path (Join-Path $StageDir 'install-service.ps1') -Encoding UTF8

  @'
$ErrorActionPreference = 'SilentlyContinue'
$Here = Split-Path -Parent $MyInvocation.MyCommand.Path
Unregister-ScheduledTask -TaskName 'DoraboraWatchdog' -Confirm:$false
Stop-ScheduledTask -TaskName 'DoraboraDaemon'
Unregister-ScheduledTask -TaskName 'DoraboraDaemon' -Confirm:$false
taskkill.exe /IM dorabora_daemon.exe /F | Out-Null
attrib.exe -R (Join-Path $Here 'dorabora_daemon.exe') | Out-Null
attrib.exe -R (Join-Path $Here 'dorabora_nmh.exe') | Out-Null
attrib.exe -R (Join-Path $Here 'com.dorabora.daemon.json') | Out-Null
attrib.exe -R (Join-Path $Here 'run-daemon.cmd') | Out-Null
foreach ($RegKey in @(
  'HKLM\SOFTWARE\Chromium\NativeMessagingHosts\com.dorabora.daemon',
  'HKLM\SOFTWARE\Google\Chrome\NativeMessagingHosts\com.dorabora.daemon'
)) {
  reg.exe delete $RegKey /f | Out-Null
}
$Hosts = Join-Path $env:SystemRoot 'System32\drivers\etc\hosts'
if (Test-Path $Hosts) {
  attrib.exe -R $Hosts | Out-Null
  $Lines = Get-Content $Hosts
  $Out = New-Object System.Collections.Generic.List[string]
  $Inside = $false
  foreach ($L in $Lines) {
    if ($L.Trim() -eq '# BEGIN DORABORA MANAGED BLOCK') { $Inside = $true; continue }
    if ($L.Trim() -eq '# END DORABORA MANAGED BLOCK') { $Inside = $false; continue }
    if (-not $Inside) { $Out.Add($L) }
  }
  [System.IO.File]::WriteAllLines($Hosts, $Out)
  ipconfig.exe /flushdns | Out-Null
}
$DataDir = Join-Path $env:ProgramData 'Dorabora'
if (Test-Path $DataDir) {
  Remove-Item -Recurse -Force $DataDir -ErrorAction SilentlyContinue
}
'@ | Set-Content -Path (Join-Path $StageDir 'uninstall-service.ps1') -Encoding UTF8

  Write-Host '==> Compressing portable Dorabora Windows .zip...'
  $ZipOut = Join-Path $OutDir "Dorabora_${Version}_windows_x64.zip"
  Compress-Archive -Path "$StageDir\*" -DestinationPath $ZipOut -CompressionLevel Optimal -Force

  $Iscc = 'C:\Program Files (x86)\Inno Setup 6\ISCC.exe'
  if (-not (Test-Path $Iscc)) {
    throw "Inno Setup 6 compiler not found at $Iscc"
  }
  Write-Host '==> Building Dorabora Windows Setup .exe via Inno Setup 6...'
  $IssPath = Join-Path $RootDir 'desktop\packaging\windows\dorabora.iss'
  & $Iscc "/DMyAppVersion=$Version" "/DStageDir=$StageDir" "/DOutDir=$OutDir" $IssPath
  if ($LASTEXITCODE -ne 0) {
    throw "Inno Setup failed with exit code $LASTEXITCODE"
  }

  Write-Host "Done! Windows installers generated in ${OutDir}:"
  Get-ChildItem $OutDir
} finally {
  if (Test-Path $WorkDir) { Remove-Item -Recurse -Force $WorkDir -ErrorAction SilentlyContinue }
}
