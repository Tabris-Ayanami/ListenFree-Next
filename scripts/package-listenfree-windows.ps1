# Package a fresh, unmixed stable MSVC bundle. Never package the user's installation.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Bundle,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [string]$ChineseMessages,
    [string]$Compiler = (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$src = (Resolve-Path -LiteralPath $Bundle).Path
$dest = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $dest) {throw 'Choose a new installer output directory.'}
if ($dest.StartsWith("$src\",[StringComparison]::OrdinalIgnoreCase)) {throw 'Keep installer output separate from the bundle.'}
if (((Get-Item -LiteralPath $src).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    (Get-ChildItem -LiteralPath $src -Force -Recurse -Attributes ReparsePoint)) {throw 'Refusing a redirected bundle.'}
$names = @('ListenFreeNext.exe','listenfree-core.exe','listenfree-sourcehost.exe')
$files = $names + @('ListenFreeNext.portable','BUILD.txt','LICENSE-Meliora.txt','UPSTREAM.md','third-party-notices')
if (Compare-Object $files @((Get-ChildItem -LiteralPath $src -Force).Name)) {throw 'Expecting a clean build directory without a user profile.'}
$revision = (& git.exe -C $root rev-parse HEAD).Trim()
$manifest = Get-Content -LiteralPath (Join-Path $src 'BUILD.txt')
foreach ($line in @("Source: $revision",'Channel: stable','Profile: release','Target: x86_64-pc-windows-msvc')) {
    if ($manifest -notcontains $line) {throw "Missing build record $line"}
}
$keys = @('SHA256','PlaybackCore SHA256','SourceHost SHA256')
for ($i=0; $i -lt $names.Length; $i++) {
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $src $names[$i])).Hash
    if ($manifest -notcontains "$($keys[$i]): $hash") {throw "Binary hash mismatch for $($names[$i])"}
}
$version = (Get-Item -LiteralPath (Join-Path $src $names[0])).VersionInfo.ProductVersion
if ($version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') {throw 'Missing stable version resource.'}
$null = New-Item -ItemType Directory -Path $dest
$work = New-Item -ItemType Directory -Path (Join-Path $dest 'inputs')
if (!$ChineseMessages) {
    $ChineseMessages = Join-Path $work.FullName 'ChineseSimplified.isl'
    $uri = 'https://raw.githubusercontent.com/jrsoftware/issrc/6ef32198ef1f7b7b375cd4b6b90896c2a58eb4c2/Files/Languages/ChineseSimplified.isl'
    Invoke-WebRequest -Uri $uri -UseBasicParsing -OutFile $ChineseMessages -TimeoutSec 30
}
$messages = (Resolve-Path -LiteralPath $ChineseMessages).Path
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $messages).Hash -ne 'E0B0B350E2245F3C5E65586DFE43D574F6E7F06F2261149ABA284954B3FC9A8D') {throw 'Unknown Inno Setup translation.'}
$notices = Join-Path $work.FullName 'notices'
& python.exe -X utf8 -B (Join-Path $PSScriptRoot 'prepare-windows-notices.py') $notices
if ($LASTEXITCODE) {throw 'Notice preparation failed.'}
& $Compiler '/Q' "/DBundle=$src" "/DDestination=$dest" "/DAppVersion=$version" "/DChineseFile=$messages" "/DNotices=$notices" (Join-Path $PSScriptRoot 'windows\ListenFreeNext.iss')
if ($LASTEXITCODE) {throw 'Installer compilation failed.'}
$name = "ListenFree-Next-v$version-windows-x64-setup.exe"
$setup = Get-Item -LiteralPath (Join-Path $dest $name)
$sha = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText((Join-Path $dest 'SHA256SUMS.txt'), "$sha  $name" + [char]10, [Text.Encoding]::ASCII)
Write-Host "Built $($setup.FullName) SHA256 $sha"
