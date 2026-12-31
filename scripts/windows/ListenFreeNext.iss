; Build via scripts/package-listenfree-windows.ps1. Only whitelisted files from
; a clean Release staging directory are included. Keep the profile on uninstall.
[Setup]
AppId={{3F97B9F9-1EF5-4421-95B7-BE49E8A068D1}
AppName=ListenFree Next
AppVersion={#AppVersion}
AppPublisher=Tabris-Ayanami
AppPublisherURL=https://github.com/Tabris-Ayanami/ListenFree-Next
AppUpdatesURL=https://github.com/Tabris-Ayanami/ListenFree-Next/releases
AppMutex=Local\ListenFreeNextPreviewSingleInstance
SetupMutex=Local\ListenFreeNextSetup
Uninstallable=not PortableUpdate
CreateUninstallRegKey=not PortableUpdate
DefaultDirName={localappdata}\Programs\ListenFree Next
DefaultGroupName=ListenFree Next
DisableDirPage=no
DisableProgramGroupPage=yes
AllowNoIcons=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
CloseApplications=no
RestartApplications=no
SetupIconFile=..\..\rust\listenfree\assets\app.ico
UninstallDisplayIcon={app}\ListenFreeNext.exe
VersionInfoVersion={#AppVersion}.0
VersionInfoProductVersion={#AppVersion}.0
VersionInfoProductName=ListenFree Next
VersionInfoDescription=ListenFree Next Setup
OutputDir={#Destination}
OutputBaseFilename=ListenFree-Next-v{#AppVersion}-windows-x64-setup
WizardStyle=modern
Compression=lzma2/normal
SolidCompression=yes
SetupLogging=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh"; MessagesFile: "{#ChineseFile}"

[CustomMessages]
en.Busy=Close ListenFree Next and its playback core before upgrading.
zh.Busy=请先退出 ListenFree Next 和后台播放核心，再重新安装。
en.Foreign=Select an empty folder or the directory of a previous ListenFree Next installation.
zh.Foreign=请选择空文件夹或已有的 ListenFree Next 安装目录。
en.Older=This folder contains a newer version of ListenFree Next.
zh.Older=该目录内已有更高版本的 ListenFree Next。
en.RestartFailed=Please start ListenFree Next from its installation folder.
zh.RestartFailed=请从安装目录重新启动 ListenFree Next。

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Bundle}\ListenFreeNext.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bundle}\listenfree-core.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bundle}\listenfree-sourcehost.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bundle}\ListenFreeNext.portable"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bundle}\BUILD.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bundle}\LICENSE-Meliora.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bundle}\UPSTREAM.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bundle}\third-party-notices\*"; DestDir: "{app}\third-party-notices"; Flags: ignoreversion recursesubdirs
Source: "{#Notices}\*"; DestDir: "{app}\third-party-notices"; Flags: ignoreversion

[Icons]
Name: "{group}\ListenFree Next"; Filename: "{app}\ListenFreeNext.exe"; WorkingDir: "{app}"; Check: not InAppUpdate
Name: "{userdesktop}\ListenFree Next"; Filename: "{app}\ListenFreeNext.exe"; WorkingDir: "{app}"; Tasks: desktopicon; Check: not InAppUpdate

[Run]
Filename: "{app}\ListenFreeNext.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,ListenFree Next}"; Flags: postinstall nowait skipifsilent unchecked

[Code]
var
  RestartFolder: String;

function InAppUpdate: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:LFUPDATE|0}') = '1');
end;

function PortableUpdate: Boolean;
begin
  Result := InAppUpdate and (ExpandConstant('{param:LFPORTABLE|0}') = '1');
end;

function InitializeSetup: Boolean;
var
  I: Integer;
begin
  Result := True;
  if not InAppUpdate then Exit;
  { InitializeSetup runs before Inno's AppMutex check. Allow GPUI to
    flush settings and drop its mutex. Never terminate a running player. }
  for I := 1 to 300 do begin
    if not CheckForMutexes('Local\ListenFreeNextPreviewSingleInstance') then Exit;
    Sleep(100);
  end;
  { On timeout the ordinary AppMutex and locked-file checks still apply. }
end;

function HasChildren(const Folder: String): Boolean;
var
  Item: TFindRec;
begin
  Result := False;
  if FindFirst(Folder + '\*', Item) then
  try
    repeat
      if (Item.Name <> '.') and (Item.Name <> '..') then begin
        Result := True;
        Exit;
      end;
    until not FindNext(Item);
  finally
    FindClose(Item);
  end;
end;

function IsLocked(const FileName: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if not FileExists(FileName) then Exit;
  try
    Stream := TFileStream.Create(FileName, fmOpenReadWrite or fmShareExclusive);
    Stream.Free;
  except
    Result := True;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Folder, Main, Profile: String;
  Marker: AnsiString;
  Installed, Incoming: Int64;
  I: Integer;
begin
  RestartFolder := '';
  Result := CustomMessage('Foreign');
  Folder := ExpandConstant('{app}');
  Main := Folder + '\ListenFreeNext.exe';
  Profile := Folder + '\ListenFreeNextPreview-data';
  if InAppUpdate then begin
    if not FileExists(Main) or not FileExists(Folder + '\listenfree-core.exe') or
      not FileExists(Folder + '\listenfree-sourcehost.exe') then Exit;
    if not GetPackedVersion(Main, Installed) or
      not StrToVersion('{#AppVersion}.0', Incoming) then Exit;
    if ComparePackedVersion(Installed, Incoming) >= 0 then begin
      Result := CustomMessage('Older');
      Exit;
    end;
  end else if not HasChildren(Folder) then begin
    Result := '';
    Exit;
  end;
  if DirExists(Profile) then begin
    if not LoadStringFromFile(Profile + '\.listenfree-next-preview-profile', Marker) then Exit;
    if Marker <> 'ListenFree Next Preview profile v1' + #10 then Exit;
  end;
  if FileExists(Main) then begin
    if not LoadStringFromFile(Folder + '\ListenFreeNext.portable', Marker) then Exit;
    if Marker <> 'ListenFree Next Preview portable v1' + #10 then Exit;
    if GetPackedVersion(Main, Installed) and StrToVersion('{#AppVersion}.0', Incoming) then
      if ComparePackedVersion(Installed, Incoming) > 0 then begin
        Result := CustomMessage('Older');
        Exit;
      end;
  end else if not DirExists(Profile) then Exit;
  Result := CustomMessage('Busy');
  if InAppUpdate then begin
    for I := 1 to 100 do begin
      if not (IsLocked(Main) or IsLocked(Folder + '\listenfree-core.exe') or
        IsLocked(Folder + '\listenfree-sourcehost.exe')) then Break;
      Sleep(100);
    end;
  end;
  if IsLocked(Main) or IsLocked(Folder + '\listenfree-core.exe') or
    IsLocked(Folder + '\listenfree-sourcehost.exe') then Exit;
  if InAppUpdate then RestartFolder := Folder;
  Result := '';
end;

procedure DeinitializeSetup;
var
  Code: Integer;
begin
  { Only a validated, previously installed copy can be restarted, including
    after Inno has rolled back a failed write. No user-supplied command. }
  if RestartFolder = '' then Exit;
  if not Exec(RestartFolder + '\ListenFreeNext.exe', '', RestartFolder,
    SW_SHOWNORMAL, ewNoWait, Code) then
    SuppressibleMsgBox(CustomMessage('RestartFailed'), mbError, MB_OK, IDOK);
end;
